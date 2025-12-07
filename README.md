# rst-jay

Rust port of the jay parser generator (itself a Java/C# adaptation of Berkeley Yacc). The original C sources live at https://github.com/mono/mono/tree/main/mcs/jay. This crate keeps the behavior and output format of the classic tool while providing a modern Rust implementation and CLI.

## Heritage

- Based on Berkeley Yacc (LALR(1) parser generator). Berkeley Yacc is public domain; its structures and algorithms are taken from public documents or written by the original author.
- Java/C# jay variant by Axel Schreiner (`axel.schreiner@informatik.uni-osnabrueck.de`), derived from the BSD-Lite Berkeley Yacc drop. Key changes from that variant (as documented in `README.jay`) include removal of `%union`, `output_file`, and related options; Java/C# skeletons; and filter-style behavior.
- This Rust port preserves that feature set and table layout, and generates C# output compatible with the historic jay skeletons.

## Notable differences vs. AT&T Yacc

- `%union` is not supported (same as jay). The value stack is `Object` in the generated C#; `<tag>` sets a class, casts are emitted for `$n` and `$<tag>$`, but not for `$$`.
- Uses the jay skeletons (`skeleton`, `skeleton.cs`); debug hooks follow the jay style.
- Emits verbose `y.output` identical to the original jay output (state cores, actions, conflicts, table summary).

## Building and running

```sh
# From the repo root
cargo run --manifest-path Cargo.toml -- --csharp -v -b y -o out.cs grammar.y < skeleton.cs
```

Flags mirror jay:
- `-c`/`--csharp` include `#line` directives for C# output.
- `-t`/`--debug` include debug hooks.
- `-v`/`--verbose` writes `y.output`.
- `-b`/`--file-prefix` sets the output prefix (default `y`).
- `-o` writes the parser to the given path; otherwise stdout.

## License and notices

- Berkeley Yacc is public domain and distributed without warranty (“The code is certain to contain errors…”).
- The original jay Java/C# adaptation and this Rust port preserve the same public-domain terms; see `README.jay` for historical notes and change list.
