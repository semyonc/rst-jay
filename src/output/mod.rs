//! Output generation for the parser generator.
//!
//! This module handles:
//! - Skeleton file processing
//! - Code generation (parse tables, semantic actions)
//! - Verbose output generation (y.output)

pub mod codegen;
pub mod skeleton;
pub mod verbose;

pub use codegen::{CodeGenerator, OutputWriter};
pub use skeleton::{SkeletonLine, SkeletonProcessor};
pub use verbose::VerboseWriter;
