use std::io::{BufReader, Cursor, Read};

use anyhow::{ensure, Result};
use quick_xml::{events::Event, name::ResolveResult, NsReader};

use super::ext;

pub(super) fn supports(path: &str) -> bool {
    matches!(ext(path).as_str(), "docx" | "pdf" | "rtf")
}

pub(super) fn text(path: &str, bytes: &[u8]) -> Result<String> {
    let result = match ext(path).as_str() {
        "docx" => docx(bytes)?,
        "pdf" => {
            let pdf = std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem(bytes))
                .map_err(|_| anyhow::anyhow!("无法提取该 PDF 的文本"))??;
            ensure!(!pdf.trim().is_empty(), "PDF 没有可提取的文本层");
            pdf
        }
        "rtf" => crate::encoding::extract_rtf_text(bytes)
            .ok_or_else(|| anyhow::anyhow!("无法读取 RTF"))?,
        _ => unreachable!("document format must be checked first"),
    };
    Ok(result.replace("\r\n", "\n").replace('\r', "\n"))
}

fn docx(bytes: &[u8]) -> Result<String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    let document = archive.by_name("word/document.xml")?;
    let limit = crate::encoding::DEFAULT_MAX_TEXT_BYTES;
    ensure!(document.size() <= limit, "DOCX 的正文过大");
    let mut xml = NsReader::from_reader(BufReader::new(document.take(limit)));
    let mut out = String::new();
    let mut buffer = Vec::new();
    let mut text = false;
    loop {
        let (namespace, event) = xml.read_resolved_event_into(&mut buffer)?;
        let word = matches!(
            namespace,
            ResolveResult::Bound(uri) if matches!(uri.as_ref(),
                b"http://schemas.openxmlformats.org/wordprocessingml/2006/main"
                    | b"http://purl.oclc.org/ooxml/wordprocessingml/main"
            )
        );
        match event {
            Event::Start(e) if word && e.local_name().as_ref() == b"t" => text = true,
            Event::Text(e) if text => out.push_str(&e.unescape()?),
            Event::End(e) if word && e.local_name().as_ref() == b"t" => text = false,
            Event::End(e) if word && e.local_name().as_ref() == b"p" => out.push('\n'),
            Event::Empty(e) if word && e.local_name().as_ref() == b"tab" => out.push('\t'),
            Event::Empty(e) if word && matches!(e.local_name().as_ref(), b"br" | b"cr") => {
                out.push('\n')
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn extracts_docx_and_rtf_text_without_writing_to_source() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(
            "word/document.xml",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        let xml = r#"<doc:document xmlns:doc="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><doc:body><doc:p><doc:r><doc:t>Hi &amp; folks</doc:t><doc:tab/><doc:t>新</doc:t></doc:r></doc:p></doc:body></doc:document>"#;
        zip.write_all(xml.as_bytes()).unwrap();
        assert_eq!(
            text("a.docx", &zip.finish().unwrap().into_inner()).unwrap(),
            "Hi & folks\t新\n"
        );
        assert_eq!(
            text("a.rtf", br"{\rtf1\ansi Hello, {\b world}!}").unwrap(),
            "Hello, world!"
        );
    }

    #[test]
    fn extracts_pdf_text_layer() {
        let stream = b"BT /F1 14 Tf 10 150 Td (Sample PDF) Tj ET\n";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_owned(),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
            format!("<< /Length {} >>\nstream\n{}endstream", stream.len(), std::str::from_utf8(stream).unwrap()),
        ];
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            writeln!(pdf, "{} 0 obj\n{object}\nendobj", i + 1).unwrap();
        }
        let xref = pdf.len();
        writeln!(pdf, "xref\n0 6\n0000000000 65535 f ").unwrap();
        for offset in offsets {
            writeln!(pdf, "{offset:010} 00000 n ").unwrap();
        }
        writeln!(
            pdf,
            "trailer\n<< /Root 1 0 R /Size 6 >>\nstartxref\n{xref}\n%%EOF"
        )
        .unwrap();
        assert_eq!(text("a.pdf", &pdf).unwrap().trim(), "Sample PDF");
    }
}
