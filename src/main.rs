//! jay - LALR(1) parser generator for C#
//!
//! This is a Rust port of jay, originally derived from Berkeley Yacc.
//! It reads grammar specifications in yacc format and generates C# parser code.

use anyhow::{Context, Result};
use clap::Parser;
use std::fs::File;
use std::io::{self, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use rst_jay::{
    build_lr0, build_parse_table, compute_lalr, parse_file, CodeGenerator, Config, ConflictSummary,
    SkeletonProcessor, VerboseWriter, DEFAULT_SKEL_DIRECTORY,
};

/// LALR(1) parser generator for C#.
///
/// Jay reads a grammar specification from INPUT_FILE and generates
/// a parser. The skeleton file is read from stdin.
#[derive(Parser, Debug)]
#[command(name = "jay")]
#[command(author = "Originally by Robert Corbett, C# port by Miguel de Icaza, Rust port")]
#[command(version)]
#[command(about = "LALR(1) parser generator for C#", long_about = None)]
struct Args {
    /// Generate C# output (use #line directives)
    #[arg(short = 'c', long = "csharp")]
    csharp: bool,

    /// Include debugging code in generated parser
    #[arg(short = 't', long = "debug")]
    debug: bool,

    /// Generate verbose output file (y.output)
    #[arg(short = 'v', long = "verbose")]
    verbose: bool,

    /// File prefix for output files
    #[arg(short = 'b', long = "file-prefix", default_value = "y")]
    file_prefix: String,

    /// Output file name (default: stdout)
    #[arg(short = 'o', long = "output")]
    output: Option<PathBuf>,

    /// Print skeleton directory and exit
    #[arg(short = 'p', long = "print-skel-dir")]
    print_skel_dir: bool,

    /// Input grammar file (use '-' for stdin)
    #[arg(value_name = "INPUT_FILE")]
    input: Option<PathBuf>,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("jay: {:#}", e);
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let args = Args::parse();

    // Handle -p flag: print skeleton directory and exit
    if args.print_skel_dir {
        println!("{}", DEFAULT_SKEL_DIRECTORY);
        return Ok(());
    }

    // Require input file
    let input_path = args.input.context("missing input file")?;

    // Build configuration
    let config = Config {
        csharp: args.csharp,
        debug: args.debug,
        verbose: args.verbose,
        file_prefix: args.file_prefix.clone(),
        skel_directory: DEFAULT_SKEL_DIRECTORY.to_string(),
    };

    // Open input file
    let input_file: Box<dyn Read> = if input_path.as_os_str() == "-" {
        Box::new(io::stdin())
    } else {
        let file = File::open(&input_path)
            .with_context(|| format!("cannot open \"{}\"", input_path.display()))?;
        Box::new(BufReader::new(file))
    };

    // Open output file
    let mut output: Box<dyn Write> = match &args.output {
        Some(path) => {
            let file = File::create(path)
                .with_context(|| format!("cannot create \"{}\"", path.display()))?;
            Box::new(file)
        }
        None => Box::new(io::stdout()),
    };

    // Open verbose file if requested
    let verbose_file = if args.verbose {
        let verbose_path = format!("{}.output", args.file_prefix);
        Some(
            File::create(&verbose_path)
                .with_context(|| format!("cannot create \"{}\"", verbose_path))?,
        )
    } else {
        None
    };

    // Drop the input_file handle since parse_file will open it again
    drop(input_file);

    // Parse the grammar file
    let (grammar, diagnostics) = parse_file(&input_path)
        .with_context(|| format!("failed to parse \"{}\"", input_path.display()))?;

    // Print any warnings
    if diagnostics.has_warnings() {
        diagnostics.print_warnings();
    }

    // Print grammar summary
    eprintln!(
        "jay: {} terminals, {} non-terminals, {} rules",
        grammar.num_terminals(),
        grammar.num_non_terminals(),
        grammar.num_rules()
    );

    // Phase 3: Build LR(0) automaton
    eprintln!("jay: building LR(0) automaton...");
    let automaton = build_lr0(&grammar);
    eprintln!("jay: {} states", automaton.num_states());

    // Phase 4: Compute LALR(1) lookaheads
    eprintln!("jay: computing LALR(1) lookaheads...");
    let lalr = compute_lalr(&grammar, &automaton);
    eprintln!(
        "jay: {} gotos, {} lookahead entries",
        lalr.goto_map.num_gotos(),
        lalr.lookaheads.len()
    );

    // Phase 5: Build parse tables and resolve conflicts
    eprintln!("jay: building parse tables...");
    let parse_table = build_parse_table(&grammar, &automaton, &lalr);

    // Report conflicts
    let conflict_summary = ConflictSummary::from_conflicts(&parse_table.conflicts);
    if conflict_summary.sr_total > 0 || conflict_summary.rr_total > 0 {
        eprintln!("jay: {}", conflict_summary);
    }

    // Phase 6: Generate output
    eprintln!("jay: generating output...");

    // Get input file name for source references
    let input_file_name = input_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("input.y");

    // Create code generator
    let generator = CodeGenerator::new(
        &config,
        &grammar,
        &automaton,
        &lalr,
        &parse_table,
        input_file_name,
    );

    // Process skeleton from stdin
    let mut processor = SkeletonProcessor::new(&config, generator, &mut output);
    processor
        .process(io::stdin())
        .context("failed to process skeleton file")?;

    // Write verbose output if requested
    if let Some(mut vf) = verbose_file {
        let verbose_writer =
            VerboseWriter::new(&grammar, &automaton, &lalr, &parse_table, input_file_name);
        verbose_writer
            .write(&mut vf)
            .context("failed to write verbose output")?;
    }

    eprintln!("jay: done");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn verify_cli() {
        // Verify CLI configuration is valid
        Args::command().debug_assert();
    }

    #[test]
    fn test_args_parsing() {
        // Test basic argument parsing
        let args = Args::parse_from(["jay", "-c", "-t", "-v", "input.y"]);
        assert!(args.csharp);
        assert!(args.debug);
        assert!(args.verbose);
        assert_eq!(args.input, Some(PathBuf::from("input.y")));
    }

    #[test]
    fn test_args_with_output() {
        let args = Args::parse_from(["jay", "-o", "output.cs", "input.y"]);
        assert_eq!(args.output, Some(PathBuf::from("output.cs")));
        assert_eq!(args.input, Some(PathBuf::from("input.y")));
    }

    #[test]
    fn test_args_file_prefix() {
        let args = Args::parse_from(["jay", "-b", "parser", "input.y"]);
        assert_eq!(args.file_prefix, "parser");
    }

    #[test]
    fn test_args_print_skel_dir() {
        let args = Args::parse_from(["jay", "-p"]);
        assert!(args.print_skel_dir);
    }

    #[test]
    fn test_args_combined_flags() {
        // Test that flags can be combined like -ctv
        let args = Args::parse_from(["jay", "-ctv", "input.y"]);
        assert!(args.csharp);
        assert!(args.debug);
        assert!(args.verbose);
    }
}
