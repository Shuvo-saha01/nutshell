//! Built-in spreadsheet conversions: CSV → XLSX and XLSX/XLS/ODS → CSV.
//!
//! These are the most common data conversions and don't need LibreOffice.

use std::io::Read;
use std::path::Path;

use calamine::{open_workbook_auto, Data, Reader};
use rust_xlsxwriter::Workbook;

use crate::conversion::{ConvertError, ConvertOptions, Ctx, Produced};

const XLSX_MAX_ROWS: usize = 1_048_576;
const XLSX_MAX_COLS: usize = 16_384;

/// Read a text file as UTF-8, falling back to Windows-1252/Latin-1 for
/// legacy exports. Strips a UTF-8 BOM.
pub fn read_text(path: &Path) -> Result<String, ConvertError> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.read_to_end(&mut bytes)?;
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&bytes);
    Ok(match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    })
}

/// Guess the delimiter from the first lines: the candidate that appears a
/// consistent, non-zero number of times (outside quotes) wins.
pub fn sniff_delimiter(path: &Path) -> u8 {
    if path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("tsv")).unwrap_or(false) {
        return b'\t';
    }
    let mut head = String::new();
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.take(64 * 1024).read_to_string(&mut head);
    }
    sniff_delimiter_str(&head)
}

pub fn sniff_delimiter_str(text: &str) -> u8 {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).take(20).collect();
    if lines.is_empty() {
        return b',';
    }
    let count = |line: &str, d: char| {
        let mut in_q = false;
        line.chars().filter(|&c| {
            if c == '"' {
                in_q = !in_q;
            }
            !in_q && c == d
        }).count()
    };
    let mut best = (b',', 0usize, false);
    for d in [',', ';', '\t', '|'] {
        let counts: Vec<usize> = lines.iter().map(|l| count(l, d)).collect();
        let first = counts[0];
        let consistent = first > 0 && counts.iter().all(|&c| c == first);
        let score = first;
        if (consistent && !best.2) || (consistent == best.2 && score > best.1) {
            best = (d as u8, score, consistent);
        }
    }
    best.0
}

/// Is this CSV field safe to store as a number without changing its meaning?
/// Leading zeros ("007"), long IDs (>15 digits) and formatted numbers stay text.
pub fn as_number(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() || t != s {
        return None;
    }
    let body = t.strip_prefix('-').unwrap_or(t);
    let (mantissa, exp) = match body.find(['e', 'E']) {
        Some(i) => (&body[..i], Some(&body[i + 1..])),
        None => (body, None),
    };
    let (int, frac) = match mantissa.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (mantissa, None),
    };
    if int.is_empty() || !int.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if int.len() > 1 && int.starts_with('0') {
        return None;
    }
    if let Some(f) = frac {
        if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    if let Some(e) = exp {
        let e = e.strip_prefix(['+', '-']).unwrap_or(e);
        if e.is_empty() || !e.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    let digits = int.len() + frac.map(str::len).unwrap_or(0);
    if digits > 15 {
        return None;
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn sheet_name_from(path: &Path) -> String {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let cleaned: String = stem
        .chars()
        .map(|c| if "[]:*?/\\".contains(c) { '_' } else { c })
        .take(31)
        .collect();
    let cleaned = cleaned.trim_matches('\'').trim().to_string();
    if cleaned.is_empty() { "Sheet1".into() } else { cleaned }
}

pub fn csv_to_xlsx(input: &Path, out: &Path) -> Result<(), ConvertError> {
    let text = read_text(input)?;
    let delim = if input.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("tsv")).unwrap_or(false) {
        b'\t'
    } else {
        sniff_delimiter_str(&text)
    };
    let mut rdr = csv::ReaderBuilder::new()
        .delimiter(delim)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());

    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name(sheet_name_from(input)).map_err(|e| ConvertError::engine("Couldn't create the worksheet.", e.to_string()))?;
    let err = |e: rust_xlsxwriter::XlsxError| ConvertError::engine("The spreadsheet couldn't be written.", e.to_string());

    for (r, rec) in rdr.records().enumerate() {
        let rec = rec.map_err(|e| ConvertError::engine("This CSV file is malformed.", e.to_string()))?;
        if r >= XLSX_MAX_ROWS {
            return Err(ConvertError::InvalidInput("This CSV has more rows than Excel supports (1,048,576).".into()));
        }
        if rec.len() > XLSX_MAX_COLS {
            return Err(ConvertError::InvalidInput("This CSV has more columns than Excel supports (16,384).".into()));
        }
        for (c, field) in rec.iter().enumerate() {
            if field.is_empty() {
                continue;
            }
            match as_number(field) {
                Some(n) => ws.write_number(r as u32, c as u16, n).map_err(err)?,
                None => ws.write_string(r as u32, c as u16, field).map_err(err)?,
            };
        }
    }
    ws.autofit();
    wb.save(out).map_err(err)?;
    Ok(())
}

/// Format a float like a spreadsheet would display it in General format:
/// at most 15 significant digits, no trailing zeros.
pub fn format_float(f: f64) -> String {
    if f == f.trunc() && f.abs() < 1e15 {
        return format!("{}", f as i64);
    }
    let mag = f.abs().log10().floor() as i32 + 1;
    let decimals = (15 - mag).clamp(0, 15) as usize;
    let s = format!("{f:.decimals$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if s == "-0" { "0".into() } else { s }
}

fn cell_text(d: &Data) -> String {
    match d {
        Data::Empty => String::new(),
        Data::String(s) => s.clone(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => format_float(*f),
        Data::Bool(b) => if *b { "TRUE".into() } else { "FALSE".into() },
        Data::DateTime(dt) => match dt.as_datetime() {
            Some(t) if t.time() == chrono::NaiveTime::MIN => t.format("%Y-%m-%d").to_string(),
            Some(t) => t.format("%Y-%m-%d %H:%M:%S").to_string(),
            None => format_float(dt.as_f64()),
        },
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        Data::Error(e) => format!("#{e:?}").to_uppercase(),
    }
}

pub fn list_sheets(path: &Path) -> Result<Vec<String>, ConvertError> {
    let wb = open_workbook_auto(path).map_err(|e| ConvertError::engine("This spreadsheet couldn't be opened.", e.to_string()))?;
    Ok(wb.sheet_names().to_vec())
}

pub fn sheet_to_csv(input: &Path, sheet: Option<&str>, out: &Path) -> Result<(), ConvertError> {
    let mut wb = open_workbook_auto(input).map_err(|e| {
        let s = e.to_string();
        let msg = if s.to_lowercase().contains("password") || s.to_lowercase().contains("encrypt") {
            "This spreadsheet is password-protected."
        } else {
            "This spreadsheet appears to be damaged and couldn't be read."
        };
        ConvertError::engine(msg, s)
    })?;
    let names = wb.sheet_names().to_vec();
    let name = match sheet {
        Some(s) if names.iter().any(|n| n == s) => s.to_string(),
        Some(s) => return Err(ConvertError::InvalidInput(format!("The sheet “{s}” doesn't exist in this file."))),
        None => names.first().cloned().ok_or_else(|| ConvertError::InvalidInput("This spreadsheet has no sheets.".into()))?,
    };
    let range = wb
        .worksheet_range(&name)
        .map_err(|e| ConvertError::engine("This sheet couldn't be read.", e.to_string()))?;

    let mut w = csv::WriterBuilder::new().flexible(true).from_path(out).map_err(|e| ConvertError::Io(e.to_string()))?;
    let (r0, c0) = range.start().unwrap_or((0, 0));
    let width = range.width() + c0 as usize;
    for _ in 0..r0 {
        w.write_record(vec![""; width]).map_err(|e| ConvertError::Io(e.to_string()))?;
    }
    for row in range.rows() {
        let mut rec: Vec<String> = vec![String::new(); c0 as usize];
        rec.extend(row.iter().map(cell_text));
        while rec.last().map(|s| s.is_empty()).unwrap_or(false) && rec.len() > 1 {
            rec.pop();
        }
        w.write_record(&rec).map_err(|e| ConvertError::Io(e.to_string()))?;
    }
    w.flush()?;
    Ok(())
}

pub async fn convert(ctx: &Ctx, input: &Path, from: &str, to: &str, opts: &ConvertOptions) -> Result<Vec<Produced>, ConvertError> {
    let out = ctx.work.join(format!("out.{to}"));
    let (input, out2, from, to, sheet) = (input.to_path_buf(), out.clone(), from.to_string(), to.to_string(), opts.sheet.clone());
    ctx.report(None, if to == "csv" { "Exporting sheet" } else { "Building workbook" });
    tokio::task::spawn_blocking(move || match (from.as_str(), to.as_str()) {
        ("csv", "xlsx") => csv_to_xlsx(&input, &out2),
        (_, "csv") => sheet_to_csv(&input, sheet.as_deref(), &out2),
        _ => Err(ConvertError::Unsupported { from, to }),
    })
    .await
    .map_err(|e| ConvertError::engine("The spreadsheet engine crashed.", e.to_string()))??;
    Ok(Produced::single(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delimiter_sniffing() {
        assert_eq!(sniff_delimiter_str("a,b,c\n1,2,3\n"), b',');
        assert_eq!(sniff_delimiter_str("a;b;c\n1,5;2;3\n"), b';');
        assert_eq!(sniff_delimiter_str("a\tb\n1\t2\n"), b'\t');
        assert_eq!(sniff_delimiter_str("\"x,y\";b\n\"1,2\";3\n"), b';');
        assert_eq!(sniff_delimiter_str(""), b',');
    }

    #[test]
    fn numbers_that_would_lose_meaning_stay_text() {
        assert_eq!(as_number("42"), Some(42.0));
        assert_eq!(as_number("-3.5"), Some(-3.5));
        assert_eq!(as_number("1e3"), Some(1000.0));
        assert_eq!(as_number("0.5"), Some(0.5));
        assert_eq!(as_number("007"), None);
        assert_eq!(as_number("4111111111111111"), None); // 16 digits
        assert_eq!(as_number("1,000"), None);
        assert_eq!(as_number(" 5"), None);
        assert_eq!(as_number("12abc"), None);
        assert_eq!(as_number("NaN"), None);
        assert_eq!(as_number("inf"), None);
        assert_eq!(as_number("."), None);
    }

    #[test]
    fn float_formatting() {
        assert_eq!(format_float(3.0), "3");
        assert_eq!(format_float(0.1 + 0.2), "0.3");
        assert_eq!(format_float(-2.5), "-2.5");
        assert_eq!(format_float(1234.5678), "1234.5678");
    }

    #[test]
    fn csv_xlsx_csv_roundtrip() {
        let d = tempfile::tempdir().unwrap();
        let csv_in = d.path().join("people.csv");
        std::fs::write(&csv_in, "name,zip,score,note\nZoë,02134,91.5,\"hello, world\"\nBob,90210,77,\n").unwrap();
        let xlsx = d.path().join("people.xlsx");
        csv_to_xlsx(&csv_in, &xlsx).unwrap();
        assert_eq!(list_sheets(&xlsx).unwrap(), vec!["people"]);
        let back = d.path().join("back.csv");
        sheet_to_csv(&xlsx, None, &back).unwrap();
        let text = std::fs::read_to_string(&back).unwrap();
        assert_eq!(text, "name,zip,score,note\nZoë,02134,91.5,\"hello, world\"\nBob,90210,77\n");
    }

    #[test]
    fn latin1_csv_is_decoded() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("legacy.csv");
        std::fs::write(&p, b"city\nK\xf6ln\n").unwrap();
        assert_eq!(read_text(&p).unwrap(), "city\nKöln\n");
    }

    #[test]
    fn missing_sheet_is_reported() {
        let d = tempfile::tempdir().unwrap();
        let csv_in = d.path().join("a.csv");
        std::fs::write(&csv_in, "x\n1\n").unwrap();
        let xlsx = d.path().join("a.xlsx");
        csv_to_xlsx(&csv_in, &xlsx).unwrap();
        let err = sheet_to_csv(&xlsx, Some("Nope"), &d.path().join("o.csv")).unwrap_err();
        assert!(err.to_string().contains("doesn't exist"));
    }
}
