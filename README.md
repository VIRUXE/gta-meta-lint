# gta-meta-lint

Fast validator for GTA V/FiveM `.meta` files.

## What it does

- Scans a single `.meta` file or an entire directory recursively.
- Validates XML parseability.
- Reports multiple errors per file with line/column positions.
- Exits with code `1` if any invalid file is found.

## Usage

Run from source:

```bash
cargo run -- "/path/to/file-or-folder"
```

Optional max errors per file:

```bash
cargo run -- "/path/to/file-or-folder" --max-errors-per-file 50
```

Build optimized binary:

```bash
cargo build --release
./target/release/gta-meta-lint "/path/to/file-or-folder"
```
