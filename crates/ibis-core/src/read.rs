//! Files read into tables (Ibis `read_parquet`, `read_csv`, `read_json`).
//!
//! The readers here are the Arrow crates', each behind the cargo feature
//! of its format (`parquet`, `csv`, `json`), and read whole files into
//! memory: the result is a table in memory ([`Table::in_memory`]) that any
//! backend can query. `Backend::read_parquet` and its siblings use them
//! unless the engine reads files itself, as DuckDB does.

use std::path::{Path, PathBuf};

use crate::error::{Error, Result};

/// A path without the scheme Ibis lets it carry (`parquet://data.parquet`).
pub fn strip_scheme(path: &str) -> &str {
    ["parquet", "csv.gz", "csv", "txt.gz", "txt", "tsv.gz", "tsv", "json", "file"]
        .iter()
        .find_map(|scheme| path.strip_prefix(scheme)?.strip_prefix("://"))
        .unwrap_or(path)
}

/// Whether a file name matches a pattern in which `*` is any run of
/// characters and `?` any one.
fn matches(pattern: &[char], name: &[char]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(),
        Some(('*', rest)) => (0..=name.len()).any(|skipped| matches(rest, &name[skipped..])),
        Some((c, rest)) => name.split_first().is_some_and(|(d, tail)| (*c == '?' || c == d) && matches(rest, tail)),
    }
}

/// The files a path names: itself, or with `*` or `?` in any of its parts
/// every file that matches, in order of name.
fn expand(pattern: &str) -> Result<Vec<PathBuf>> {
    let wild = |part: &str| part.contains(['*', '?']);
    let mut found = vec![PathBuf::new()];
    for part in Path::new(strip_scheme(pattern)).components() {
        let text = part.as_os_str().to_string_lossy();
        if !wild(&text) {
            found.iter_mut().for_each(|path| path.push(part));
            continue;
        }
        let chars: Vec<char> = text.chars().collect();
        let mut next = vec![];
        for dir in &found {
            // a directory that cannot be listed has no file that matches
            let listing = std::fs::read_dir(if dir.as_os_str().is_empty() { Path::new(".") } else { dir });
            for entry in listing.into_iter().flatten().flatten() {
                let name = entry.file_name();
                if matches(&chars, &name.to_string_lossy().chars().collect::<Vec<_>>()) {
                    next.push(dir.join(name));
                }
            }
        }
        found = next;
    }
    found.retain(|path| path.is_file());
    found.sort();
    match found.is_empty() {
        true => Err(Error::Other(format!("no files found that match the pattern \"{pattern}\""))),
        false => Ok(found),
    }
}

/// The files a list of paths names. A path that names no file is an error.
pub fn files(paths: &[&str]) -> Result<Vec<PathBuf>> {
    if paths.is_empty() {
        return Err(Error::Invalid("no path to read".into()));
    }
    Ok(paths.iter().map(|path| expand(path)).collect::<Result<Vec<_>>>()?.into_iter().flatten().collect())
}

#[cfg(any(feature = "parquet", feature = "csv", feature = "json"))]
pub(crate) use formats::*;

#[cfg(any(feature = "parquet", feature = "csv", feature = "json"))]
mod formats {
    use std::fs::File;
    use std::path::Path;

    use arrow_array::RecordBatch;
    use arrow_schema::{ArrowError, SchemaRef};

    use super::files;
    use crate::datatypes::Schema;
    use crate::error::{Error, Result};

    /// What a file held: its columns, and its rows as Arrow data.
    pub(crate) type Loaded = (Schema, Vec<RecordBatch>);

    /// A failure with the file it happened on.
    fn at<E: std::fmt::Display>(path: &Path) -> impl Fn(E) -> Error + '_ {
        move |err| Error::Other(format!("reading {}: {err}", path.display()))
    }

    /// Read every file with `one`, which is given the schema of the files
    /// before it: the first file says what the columns are.
    fn load(
        paths: &[&str],
        one: impl Fn(&Path, Option<&SchemaRef>) -> Result<(SchemaRef, Vec<RecordBatch>), ArrowError>,
    ) -> Result<Loaded> {
        let (mut schema, mut data) = (None, vec![]);
        for path in files(paths)? {
            let (columns, batches) = one(&path, schema.as_ref()).map_err(at(&path))?;
            schema.get_or_insert(columns);
            data.extend(batches);
        }
        let schema = schema.expect("files() returns at least one file");
        Ok((Schema::from_arrow(&schema)?, data))
    }

    #[cfg(feature = "parquet")]
    pub(crate) fn load_parquet(paths: &[&str]) -> Result<Loaded> {
        load(paths, |path, _| {
            let reader = parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(File::open(path)?)?;
            let schema = reader.schema().clone();
            Ok((schema, reader.build()?.collect::<Result<Vec<_>, _>>()?))
        })
    }

    /// CSV files with a header line. The types of the columns are inferred
    /// from all of the first file; a column with no value in it is a string.
    #[cfg(feature = "csv")]
    pub(crate) fn load_csv(paths: &[&str]) -> Result<Loaded> {
        use arrow_schema::{DataType, Field};
        load(paths, |path, known| {
            if path.extension().is_some_and(|ext| ext == "gz") {
                return Err(ArrowError::NotYetImplemented("compressed CSV files are not read".into()));
            }
            let format = arrow_csv::reader::Format::default().with_header(true);
            let schema = match known {
                Some(schema) => schema.clone(),
                None => {
                    let (inferred, _) = format.infer_schema(File::open(path)?, None)?;
                    let typed = |f: &std::sync::Arc<Field>| match f.data_type() {
                        DataType::Null => Field::new(f.name(), DataType::Utf8, true),
                        _ => f.as_ref().clone(),
                    };
                    std::sync::Arc::new(arrow_schema::Schema::new(
                        inferred.fields().iter().map(typed).collect::<Vec<_>>(),
                    ))
                }
            };
            let reader = arrow_csv::ReaderBuilder::new(schema.clone()).with_format(format).build(File::open(path)?)?;
            Ok((schema, reader.collect::<Result<Vec<_>, _>>()?))
        })
    }

    /// JSON files: one object per line, or an array of objects, which is
    /// what `write::json` writes. The columns are the keys of the first
    /// file's objects, with types inferred from all of them.
    #[cfg(feature = "json")]
    pub(crate) fn load_json(paths: &[&str]) -> Result<Loaded> {
        use std::io::Cursor;
        let invalid = |err: serde_json::Error| ArrowError::JsonError(err.to_string());
        load(paths, |path, known| {
            let mut text = std::fs::read(path)?;
            // arrow-json reads objects one after another: an array is unpacked
            if text.iter().find(|byte| !byte.is_ascii_whitespace()) == Some(&b'[') {
                let objects: Vec<serde_json::Value> = serde_json::from_slice(&text).map_err(invalid)?;
                text.clear();
                for object in &objects {
                    serde_json::to_writer(&mut text, object).map_err(invalid)?;
                    text.push(b'\n');
                }
            }
            let schema = match known {
                Some(schema) => schema.clone(),
                None => std::sync::Arc::new(arrow_json::reader::infer_json_schema(Cursor::new(&text), None)?.0),
            };
            let reader = arrow_json::ReaderBuilder::new(schema.clone()).build(Cursor::new(&text))?;
            Ok((schema, reader.collect::<Result<Vec<_>, _>>()?))
        })
    }
}

/// The current version of a Delta Lake table: the Parquet files its log
/// lists. A table whose files are not the whole story is refused: one
/// with partition columns (their values are in the log, not the files) or
/// with a reader feature such as deletion vectors or column mapping.
#[cfg(feature = "delta")]
pub(crate) fn load_delta(path: &str) -> Result<Loaded> {
    use deltalake_core::kernel::engine::arrow_conversion::TryIntoArrow;

    let dir = Path::new(strip_scheme(path));
    let fail = |err: &dyn std::fmt::Display| Error::Other(format!("reading {}: {err}", dir.display()));
    let location = deltalake_core::ensure_table_uri(dir.to_string_lossy()).map_err(|e| fail(&e))?;
    // Delta Lake's API is async; nothing else here is
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| fail(&e))?;
    let table = runtime.block_on(deltalake_core::open_table(location)).map_err(|e| fail(&e))?;
    let state = table.snapshot().map_err(|e| fail(&e))?;

    let protocol = state.protocol();
    let features = protocol.reader_features().unwrap_or_default();
    let plain = match protocol.min_reader_version() {
        1 => true,
        3 => features.iter().all(|feature| feature.to_string() == "timestampNtz"),
        _ => false,
    };
    if !plain {
        return Err(fail(&format_args!(
            "a table of reader version {} with the features {features:?} is more than its Parquet files",
            protocol.min_reader_version()
        )));
    }
    if !state.metadata().partition_columns().is_empty() {
        return Err(fail(&"a partitioned table is not read"));
    }

    let files: Vec<String> = table.get_file_uris().map_err(|e| fail(&e))?.collect();
    if !files.is_empty() {
        return load_parquet(&files.iter().map(String::as_str).collect::<Vec<_>>());
    }
    // No rows: the columns are the log's. They cross from Delta Lake's
    // arrow to this workspace's as an Arrow IPC stream of no batches.
    let columns: deltalake_core::arrow::datatypes::Schema =
        state.schema().as_ref().try_into_arrow().map_err(|e| fail(&e))?;
    let mut stream = vec![];
    deltalake_core::arrow::ipc::writer::StreamWriter::try_new(&mut stream, &columns)
        .and_then(|mut writer| writer.finish())
        .map_err(|e| fail(&e))?;
    let reader = arrow_ipc::reader::StreamReader::try_new(std::io::Cursor::new(stream), None)?;
    Ok((crate::Schema::from_arrow(&reader.schema())?, vec![]))
}

/// A Delta Lake table as a table in memory: the rows of its current version.
#[cfg(feature = "delta")]
pub fn delta(path: &str) -> Result<crate::Table> {
    let (schema, data) = load_delta(path)?;
    crate::Table::in_memory(schema, data)
}

/// Parquet files as a table in memory. A path may be a pattern (`*.parquet`).
#[cfg(feature = "parquet")]
pub fn parquet(paths: &[&str]) -> Result<crate::Table> {
    let (schema, data) = load_parquet(paths)?;
    crate::Table::in_memory(schema, data)
}

/// CSV files with a header line as a table in memory, the types of the
/// columns inferred from the first file. A path may be a pattern (`*.csv`).
#[cfg(feature = "csv")]
pub fn csv(paths: &[&str]) -> Result<crate::Table> {
    let (schema, data) = load_csv(paths)?;
    crate::Table::in_memory(schema, data)
}

/// JSON files as a table in memory: one object per line, or an array of
/// objects. A path may be a pattern (`*.json`).
#[cfg(feature = "json")]
pub fn json(paths: &[&str]) -> Result<crate::Table> {
    let (schema, data) = load_json(paths)?;
    crate::Table::in_memory(schema, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_matches_whole_names() {
        let matches = |pattern: &str, name: &str| {
            super::matches(&pattern.chars().collect::<Vec<_>>(), &name.chars().collect::<Vec<_>>())
        };
        assert!(matches("*.csv", "a.csv") && matches("data?.csv", "data1.csv") && matches("*", ""));
        assert!(!matches("*.csv", "a.csv.gz") && !matches("data?.csv", "data10.csv") && !matches("a", "ab"));
        assert_eq!(strip_scheme("parquet://x.parquet"), "x.parquet");
        assert_eq!(strip_scheme("x.parquet"), "x.parquet");
        assert!(files(&["no_such_dir/*.csv"]).is_err() && files(&[]).is_err());
    }

    /// Every format reads back what it wrote, and a pattern reads every file it matches.
    #[cfg(all(feature = "parquet", feature = "csv", feature = "json", feature = "delta"))]
    #[test]
    fn what_is_written_is_read_back() {
        use crate::convert::{batch_to_rows, rows_to_batch};
        use crate::{DataType, Schema, Value, write};

        let schema = Schema::of(&[("id", DataType::Int64), ("name", DataType::String), ("x", DataType::Float64)]);
        let rows = vec![
            vec![Value::Int(1), Value::String("a".into()), Value::Float(0.5)],
            vec![Value::Int(2), Value::String("b".into()), Value::Null],
        ];
        let data = [rows_to_batch(&schema, &rows).unwrap()];
        let dir = std::env::temp_dir().join(crate::scratch_name("read"));
        std::fs::create_dir_all(&dir).unwrap();
        let path = |name: &str| dir.join(name).to_string_lossy().into_owned();
        let read = |(columns, batches): Loaded| {
            let names: Vec<String> = columns.names().map(str::to_string).collect();
            let rows: Vec<Vec<Value>> = batches.iter().flat_map(|batch| batch_to_rows(batch).unwrap()).collect();
            (names, rows)
        };
        let want = (vec!["id".to_string(), "name".into(), "x".into()], rows.clone());

        write::parquet(dir.join("a.parquet").as_path(), &schema, &data, Default::default()).unwrap();
        assert_eq!(read(load_parquet(&[&path("a.parquet")]).unwrap()), want);
        write::csv(dir.join("a.csv").as_path(), &schema, &data, Default::default()).unwrap();
        assert_eq!(read(load_csv(&[&path("a.csv")]).unwrap()), want);
        write::json(dir.join("a.json").as_path(), &data).unwrap();
        assert_eq!(read(load_json(&[&path("a.json")]).unwrap()), want);
        write::delta(dir.join("a.delta").as_path(), &schema, &data).unwrap();
        assert_eq!(read(load_delta(&path("a.delta")).unwrap()), want);
        // a table that is there is not written over
        assert!(write::delta(dir.join("a.delta").as_path(), &schema, &data).is_err());

        // a result of no rows still has its columns
        write::delta(dir.join("none.delta").as_path(), &schema, &[]).unwrap();
        assert_eq!(read(load_delta(&path("none.delta")).unwrap()), (want.0.clone(), vec![]));
        write::csv(dir.join("none.csv").as_path(), &schema, &[], Default::default()).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("none.csv")).unwrap(), "id,name,x\n");

        // the writers' own options: a compression, a delimiter
        let zstd = ::parquet::file::properties::WriterProperties::builder()
            .set_compression(::parquet::basic::Compression::ZSTD(Default::default()))
            .build();
        write::parquet(dir.join("z.parquet").as_path(), &schema, &data, zstd).unwrap();
        assert_eq!(read(load_parquet(&[&path("z.parquet")]).unwrap()), want);
        let tabs = arrow_csv::WriterBuilder::new().with_delimiter(b'\t');
        write::csv(dir.join("a.tsv").as_path(), &schema, &data, tabs).unwrap();
        assert!(std::fs::read_to_string(dir.join("a.tsv")).unwrap().starts_with("id\tname\tx\n1\ta\t0.5\n"));

        // 2 rows in files of one row each, read back with a pattern
        write::parquet_dir(dir.join("parts").as_path(), &schema, &data, 1, Default::default()).unwrap();
        assert_eq!(read(load_parquet(&[&path("parts/part-*.parquet")]).unwrap()), want);

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
