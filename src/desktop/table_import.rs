use super::ext;
use crate::csvcmp::Table;
use anyhow::{ensure, Result};
use calamine::{Data, Reader};
use scraper::{ElementRef, Html, Selector};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Workbook,
    Html,
}

pub(super) fn kind(path: &str) -> Option<Kind> {
    match ext(path).as_str() {
        "xlsx" | "xls" | "xlsm" | "xlsb" | "ods" => Some(Kind::Workbook),
        "html" | "htm" => Some(Kind::Html),
        _ => None,
    }
}

fn table(rows: impl IntoIterator<Item = Vec<String>>) -> Table {
    let mut rows = rows.into_iter();
    let mut headers = rows.next().unwrap_or_default();
    for (col, header) in headers.iter_mut().enumerate() {
        if header.is_empty() {
            *header = format!("col{col}");
        }
    }
    Table {
        headers,
        rows: rows.collect(),
    }
}

pub(super) fn load(path: &str, kind: Kind) -> Result<Vec<(String, Table)>> {
    crate::encoding::check_size(path)?;
    let parts: Vec<_> = match kind {
        Kind::Workbook => {
            let mut book = calamine::open_workbook_auto(path)?;
            book.sheet_names()
                .into_iter()
                .map(|name| {
                    let sheet = book.worksheet_range(&name)?;
                    let view = table(
                        sheet
                            .rows()
                            .map(|row| row.iter().map(workbook_cell).collect()),
                    );
                    Ok((name, view))
                })
                .collect::<Result<_>>()?
        }
        Kind::Html => {
            let source = crate::encoding::read_input(path)?;
            let doc = Html::parse_document(&source.text);
            let tables = Selector::parse("table").expect("valid table selector");
            let rows = Selector::parse("tr").expect("valid row selector");
            doc.select(&tables)
                .enumerate()
                .map(|(i, element)| {
                    let title = element
                        .child_elements()
                        .find(|e| e.value().name() == "caption")
                        .map(|e| e.text().collect::<String>().trim().to_owned())
                        .filter(|v| !v.is_empty())
                        .or_else(|| element.value().id().map(str::to_owned))
                        .unwrap_or_else(|| format!("表格 {}", i + 1));
                    let data = element
                        .select(&rows)
                        .filter(|r| {
                            r.ancestors()
                                .filter_map(ElementRef::wrap)
                                .find(|e| e.value().name() == "table")
                                .is_some_and(|parent| parent.id() == element.id())
                        })
                        .map(|row| {
                            row.child_elements()
                                .filter(|c| matches!(c.value().name(), "th" | "td"))
                                .map(|cell| {
                                    cell.text()
                                        .collect::<String>()
                                        .split_whitespace()
                                        .collect::<Vec<_>>()
                                        .join(" ")
                                })
                                .collect()
                        });
                    (title, table(data))
                })
                .collect()
        }
    };
    ensure!(!parts.is_empty(), "没有可比较的工作表或 HTML 表格");
    Ok(parts)
}

fn workbook_cell(cell: &Data) -> String {
    if let Data::DateTime(value) = cell {
        if !value.is_duration() {
            if let Some(date) = value.as_datetime() {
                return date.format("%Y-%m-%dT%H:%M:%S%.f").to_string();
            }
        }
    }
    cell.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn selects_multiple_workbook_sheets_and_html_tables() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.xlsx");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let workbook = r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Jan" sheetId="1" r:id="rId1"/><sheet name="Feb" sheetId="2" r:id="rId2"/></sheets></workbook>"#;
        let relations = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/></Relationships>"#;
        let sheet = |year| {
            format!(
                r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>value</t></is></c></row><row r="2"><c r="A2"><v>{year}</v></c></row></sheetData></worksheet>"#
            )
        };
        for (name, bytes) in [
            ("_rels/.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#.to_owned()),
            ("xl/workbook.xml", workbook.to_owned()),
            ("xl/_rels/workbook.xml.rels", relations.to_owned()),
            ("xl/worksheets/sheet1.xml", sheet(10)),
            ("xl/worksheets/sheet2.xml", sheet(20)),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        let workbook = load(path.to_str().unwrap(), Kind::Workbook).unwrap();
        assert_eq!(workbook.len(), 2);
        assert_eq!((&workbook[0].0[..], &workbook[1].0[..]), ("Jan", "Feb"));
        assert_eq!(workbook[1].1.rows, [["20"]]);

        let html = dir.path().join("data.html");
        std::fs::write(&html, "<table id=first><tr><th>value<tr><td>10</table><table><caption>Second</caption><tr><th>value<tr><td>Tom &amp; Jerry</table>").unwrap();
        let tables = load(html.to_str().unwrap(), Kind::Html).unwrap();
        assert_eq!(tables[0].0, "first");
        assert_eq!(tables[1].0, "Second");
        assert_eq!(tables[1].1.rows, [["Tom & Jerry"]]);

        let spec = crate::gui::Spec {
            left: path.display().to_string(),
            right: html.display().to_string(),
            table_parts: [1, 0],
            ..Default::default()
        };
        let mut files = crate::gui::formats::TableFiles::load(&spec).unwrap();
        assert!(files.read_only());
        assert_eq!(files.tables[0].rows, [["20"]]);
        files.select_part(0, 0).unwrap();
        let (rows, _) = files.rows(None, &Default::default());
        assert_eq!(rows[1].tag, crate::gui::engine::Tag::Equal);
    }
}
