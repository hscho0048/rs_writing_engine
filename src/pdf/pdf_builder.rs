#[derive(Default)]
pub(super) struct PdfBuilder {
    objects: Vec<Option<Vec<u8>>>,
}

impl PdfBuilder {
    pub(super) fn reserve_object(&mut self) -> usize {
        self.objects.push(None);
        self.objects.len()
    }

    pub(super) fn add_object(&mut self, data: impl Into<Vec<u8>>) -> usize {
        let id = self.reserve_object();
        self.set_object(id, data);
        id
    }

    pub(super) fn add_stream(&mut self, stream: &[u8]) -> usize {
        self.add_stream_with("", stream)
    }

    /// A stream with more entries in its dictionary.
    pub(super) fn add_stream_with(&mut self, entries: &str, stream: &[u8]) -> usize {
        let mut object = format!("<< {entries}/Length {} >>\nstream\n", stream.len()).into_bytes();
        object.extend_from_slice(stream);
        if !stream.ends_with(b"\n") {
            object.push(b'\n');
        }
        object.extend_from_slice(b"endstream\n");
        self.add_object(object)
    }

    pub(super) fn set_object(&mut self, id: usize, data: impl Into<Vec<u8>>) {
        self.objects[id - 1] = Some(data.into());
    }

    pub(super) fn finish(self, root_id: usize, info_id: Option<usize>) -> Vec<u8> {
        let mut output = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut offsets = vec![0usize; self.objects.len() + 1];

        for (index, object) in self.objects.into_iter().enumerate() {
            let object_id = index + 1;
            offsets[object_id] = output.len();
            output.extend_from_slice(format!("{object_id} 0 obj\n").as_bytes());
            output.extend_from_slice(&object.unwrap_or_default());
            if !output.ends_with(b"\n") {
                output.push(b'\n');
            }
            output.extend_from_slice(b"endobj\n");
        }

        let xref_offset = output.len();
        output.extend_from_slice(format!("xref\n0 {}\n", offsets.len()).as_bytes());
        output.extend_from_slice(b"0000000000 65535 f \n");
        for offset in offsets.iter().skip(1) {
            output.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }

        output.extend_from_slice(b"trailer\n");
        if let Some(info_id) = info_id {
            output.extend_from_slice(
                format!(
                    "<< /Size {} /Root {root_id} 0 R /Info {info_id} 0 R >>\n",
                    offsets.len()
                )
                .as_bytes(),
            );
        } else {
            output.extend_from_slice(
                format!("<< /Size {} /Root {root_id} 0 R >>\n", offsets.len()).as_bytes(),
            );
        }
        output.extend_from_slice(format!("startxref\n{xref_offset}\n%%EOF\n").as_bytes());
        output
    }
}
