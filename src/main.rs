use rayon::prelude::*;
use roxmltree::Document;
use std::env;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::time::{Duration, Instant};

const DEFAULT_ROOT: &str = "/gta/v/sindicatorp/server-data/resources/[vehicles]";

#[derive(Debug, Clone)]
struct CliArgs {
    root: PathBuf,
    max_errors_per_file: usize,
}

#[derive(Debug, Clone)]
struct ScanWarning {
    path: PathBuf,
    message: String,
}

#[derive(Debug, Clone)]
struct ValidationResult {
    path: PathBuf,
    errors: Vec<ValidationError>,
}

#[derive(Debug, Clone)]
struct ValidationError {
    kind: ValidationErrorKind,
    message: String,
    line: Option<u32>,
    column: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValidationErrorKind {
    Read,
    Empty,
    Utf8,
    Xml,
}

impl fmt::Display for ValidationErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read => f.write_str("read_error"),
            Self::Empty => f.write_str("empty_file"),
            Self::Utf8 => f.write_str("utf8_error"),
            Self::Xml => f.write_str("xml_error"),
        }
    }
}

fn main() {
    let args = parse_args();

    if !args.root.exists() {
        eprintln!("Path does not exist: {}", args.root.display());
        process::exit(2);
    }

    let total_start = Instant::now();
    let scan_start = Instant::now();
    let (files, warnings) = if args.root.is_file() {
        if !is_target_meta_file(&args.root) {
            eprintln!(
                "Path is a file but not a .meta file: {}",
                args.root.display()
            );
            process::exit(2);
        }
        (vec![args.root.clone()], Vec::new())
    } else if args.root.is_dir() {
        collect_meta_files(&args.root)
    } else {
        eprintln!(
            "Path is neither a regular file nor directory: {}",
            args.root.display()
        );
        process::exit(2);
    };
    let scan_elapsed = scan_start.elapsed();

    if files.is_empty() {
        println!("No matching meta files found.");
        println!("Path: {}", args.root.display());
        if !warnings.is_empty() {
            print_scan_warnings(&warnings);
        }
        return;
    }

    let validate_start = Instant::now();
    let max_errors_per_file = args.max_errors_per_file;
    let results: Vec<ValidationResult> = files
        .par_iter()
        .map(|path| validate_file(path, max_errors_per_file))
        .collect();
    let validate_elapsed = validate_start.elapsed();
    let total_elapsed = total_start.elapsed();

    let invalid: Vec<&ValidationResult> = results
        .iter()
        .filter(|result| !result.errors.is_empty())
        .collect();
    let valid_count = results.len() - invalid.len();
    let total_error_count: usize = results.iter().map(|result| result.errors.len()).sum();

    println!("Meta validation report");
    println!("Path: {}", args.root.display());
    println!("Scope: all .meta files (recursive for directories)");
    println!("Max errors per file: {}", max_errors_per_file);
    println!("Files scanned: {}", results.len());
    println!("Valid: {}", valid_count);
    println!("Invalid: {}", invalid.len());
    println!("Total errors: {}", total_error_count);
    println!("Scan time: {}", format_duration(scan_elapsed));
    println!("Validation time: {}", format_duration(validate_elapsed));
    println!("Total time: {}", format_duration(total_elapsed));

    if !warnings.is_empty() {
        print_scan_warnings(&warnings);
    }

    if !invalid.is_empty() {
        println!();
        println!("Invalid files:");
        for result in invalid {
            println!("- {}", result.path.display());
            println!("  errors: {}", result.errors.len());
            for (index, error) in result.errors.iter().enumerate() {
                println!("  [{}] kind: {}", index + 1, error.kind);
                if let (Some(line), Some(column)) = (error.line, error.column) {
                    println!("      at: line {}, column {}", line, column);
                }
                println!("      message: {}", error.message);
            }
        }
        process::exit(1);
    }
}

fn parse_args() -> CliArgs {
    let mut root: Option<PathBuf> = None;
    let mut max_errors_per_file: usize = 25;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_help();
                process::exit(0);
            }
            "--all-meta" => {}
            "--max-errors-per-file" => {
                let Some(value) = args.next() else {
                    eprintln!("Missing value for --max-errors-per-file");
                    process::exit(2);
                };
                max_errors_per_file = parse_positive_usize("--max-errors-per-file", &value);
            }
            "--root" => {
                let Some(value) = args.next() else {
                    eprintln!("Missing value for --root");
                    process::exit(2);
                };
                root = Some(PathBuf::from(value));
            }
            _ if arg.starts_with("--max-errors-per-file=") => {
                let value = arg.trim_start_matches("--max-errors-per-file=");
                if value.is_empty() {
                    eprintln!("Missing value for --max-errors-per-file");
                    process::exit(2);
                }
                max_errors_per_file = parse_positive_usize("--max-errors-per-file", value);
            }
            _ if arg.starts_with("--root=") => {
                let value = arg.trim_start_matches("--root=");
                if value.is_empty() {
                    eprintln!("Missing value for --root");
                    process::exit(2);
                }
                root = Some(PathBuf::from(value));
            }
            _ if arg.starts_with("--") => {
                eprintln!("Unknown option: {arg}");
                process::exit(2);
            }
            _ => {
                if root.is_some() {
                    eprintln!("Unexpected argument: {arg}");
                    process::exit(2);
                }
                root = Some(PathBuf::from(arg));
            }
        }
    }

    CliArgs {
        root: root.unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(DEFAULT_ROOT))),
        max_errors_per_file,
    }
}

fn print_help() {
    println!("Usage:");
    println!("  gta-meta-lint [path] [--max-errors-per-file N]");
    println!("  gta-meta-lint --root <path> [--max-errors-per-file N]");
    println!();
    println!("Defaults:");
    println!("  path = current working directory");
    println!("  max errors per file = 25");
    println!();
    println!("Behavior:");
    println!("  - If path is a directory, validates all .meta files recursively");
    println!("  - If path is a file, validates that single .meta file");
}

fn parse_positive_usize(flag: &str, value: &str) -> usize {
    match value.parse::<usize>() {
        Ok(parsed) if parsed > 0 => parsed,
        _ => {
            eprintln!("Invalid value for {flag}: '{value}' (must be a positive integer)");
            process::exit(2);
        }
    }
}

fn format_duration(duration: Duration) -> String {
    format!("{:.2} ms", duration.as_secs_f64() * 1000.0)
}

fn print_scan_warnings(warnings: &[ScanWarning]) {
    println!();
    println!("Scan warnings: {}", warnings.len());
    for warning in warnings {
        println!("- {}: {}", warning.path.display(), warning.message);
    }
}

fn collect_meta_files(root: &Path) -> (Vec<PathBuf>, Vec<ScanWarning>) {
    let mut files = Vec::new();
    let mut warnings = Vec::new();

    walk_directory(root, &mut files, &mut warnings);
    files.sort();

    (files, warnings)
}

fn walk_directory(
    directory: &Path,
    files: &mut Vec<PathBuf>,
    warnings: &mut Vec<ScanWarning>,
) {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) => {
            warnings.push(ScanWarning {
                path: directory.to_path_buf(),
                message: format!("failed to read directory: {error}"),
            });
            return;
        }
    };

    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                warnings.push(ScanWarning {
                    path: directory.to_path_buf(),
                    message: format!("failed to read entry: {error}"),
                });
                continue;
            }
        };

        let path = entry.path();
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(error) => {
                warnings.push(ScanWarning {
                    path: path.clone(),
                    message: format!("failed to determine file type: {error}"),
                });
                continue;
            }
        };

        if file_type.is_dir() {
            walk_directory(&path, files, warnings);
            continue;
        }

        if file_type.is_file() && is_target_meta_file(&path) {
            files.push(path);
        }
    }
}

fn is_target_meta_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
        return false;
    };

    name.to_ascii_lowercase().ends_with(".meta")
}

fn validate_file(path: &Path, max_errors_per_file: usize) -> ValidationResult {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return ValidationResult {
                path: path.to_path_buf(),
                errors: vec![build_error(
                    ValidationErrorKind::Read,
                    error.to_string(),
                    None,
                    None,
                )],
            };
        }
    };

    if bytes.is_empty() {
        return ValidationResult {
            path: path.to_path_buf(),
            errors: vec![build_error(
                ValidationErrorKind::Empty,
                "file is empty".to_string(),
                None,
                None,
            )],
        };
    }

    let content = strip_utf8_bom(&bytes);
    if content.is_empty() || content.iter().all(|byte| byte.is_ascii_whitespace()) {
        return ValidationResult {
            path: path.to_path_buf(),
            errors: vec![build_error(
                ValidationErrorKind::Empty,
                "file has no XML content".to_string(),
                None,
                None,
            )],
        };
    }

    let xml = match String::from_utf8(content.to_vec()) {
        Ok(xml) => xml,
        Err(error) => {
            return ValidationResult {
                path: path.to_path_buf(),
                errors: vec![build_error(
                    ValidationErrorKind::Utf8,
                    format!("invalid UTF-8: {error}"),
                    None,
                    None,
                )],
            };
        }
    };

    ValidationResult {
        path: path.to_path_buf(),
        errors: validate_xml_text(&xml, max_errors_per_file),
    }
}

fn strip_utf8_bom(content: &[u8]) -> &[u8] {
    if content.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &content[3..]
    } else {
        content
    }
}

fn validate_xml_text(xml: &str, max_errors_per_file: usize) -> Vec<ValidationError> {
    if max_errors_per_file == 0 {
        return Vec::new();
    }

    let mut errors: Vec<ValidationError> = Vec::new();

    if let Err(error) = Document::parse(xml) {
        let position = error.pos();
        push_unique_error(
            &mut errors,
            build_error(
                ValidationErrorKind::Xml,
                error.to_string(),
                Some(position.row),
                Some(position.col),
            ),
            max_errors_per_file,
        );
    } else {
        return errors;
    }

    let mut start_index = 0usize;
    let mut iterations = 0usize;
    let max_iterations = max_errors_per_file.saturating_mul(50).max(50);

    while errors.len() < max_errors_per_file && start_index < xml.len() && iterations < max_iterations {
        iterations += 1;

        let fragment_error = first_fragment_error(xml, start_index);
        let Some(error) = fragment_error else {
            break;
        };

        let position = error.pos();
        push_unique_error(
            &mut errors,
            build_error(
                ValidationErrorKind::Xml,
                error.to_string(),
                Some(position.row),
                Some(position.col),
            ),
            max_errors_per_file,
        );

        let Some(byte_index) = line_col_to_byte_index(xml, position.row as usize, position.col as usize) else {
            start_index = start_index.saturating_add(1);
            continue;
        };

        let mut next_index = byte_index.saturating_add(1);
        if next_index <= start_index {
            next_index = start_index.saturating_add(1);
        }

        if next_index < xml.len() {
            if let Some(relative) = xml[next_index..].find('<') {
                next_index += relative;
            }
        }

        start_index = next_index;
    }

    errors.sort_by_key(|error| (error.line.unwrap_or(0), error.column.unwrap_or(0), error.message.clone()));
    errors
}

fn first_fragment_error(xml: &str, start_index: usize) -> Option<xmlparser::Error> {
    if start_index >= xml.len() {
        return None;
    }

    let range = start_index..xml.len();
    for token in xmlparser::Tokenizer::from_fragment(xml, range) {
        if let Err(error) = token {
            return Some(error);
        }
    }

    None
}

fn line_col_to_byte_index(text: &str, line: usize, column: usize) -> Option<usize> {
    if line == 0 || column == 0 {
        return None;
    }

    let mut current_line = 1usize;
    let mut current_column = 1usize;

    for (index, ch) in text.char_indices() {
        if current_line == line && current_column == column {
            return Some(index);
        }

        if ch == '\n' {
            current_line += 1;
            current_column = 1;
        } else {
            current_column += 1;
        }
    }

    if current_line == line && current_column == column {
        return Some(text.len());
    }

    None
}

fn push_unique_error(
    errors: &mut Vec<ValidationError>,
    candidate: ValidationError,
    max_errors_per_file: usize,
) {
    if errors.len() >= max_errors_per_file {
        return;
    }

    let exists = errors.iter().any(|existing| {
        existing.kind == candidate.kind
            && existing.message == candidate.message
            && existing.line == candidate.line
            && existing.column == candidate.column
    });

    if !exists {
        errors.push(candidate);
    }
}

fn build_error(
    kind: ValidationErrorKind,
    message: String,
    line: Option<u32>,
    column: Option<u32>,
) -> ValidationError {
    ValidationError {
        kind,
        message,
        line,
        column,
    }
}
