/// The resources a compiled Source 2 file refers to, like `materials/a.vmat`, in lower case.
///
/// Empty when there are none or when the file cannot be understood.
pub fn references(data: &[u8]) -> Vec<String> {
	reference_block(data).and_then(read_references).unwrap_or_default()
}

/// The file's `RERL` block. The header is `size: u32, header: u16, version: u16, blocks: u32, count: u32`, and each
/// block `kind: [u8; 4], data: u32, length: u32`. Offsets are relative to their own field.
fn reference_block(data: &[u8]) -> Option<&[u8]> {
	let blocks = 8 + u32_at(data, 8)?;
	let count = u32_at(data, 12)?;
	// No file has more than a few dozen blocks
	for i in 0..count.min(1024) {
		let block = blocks.checked_add(i * 12)?;
		if data.get(block..block + 4)? == b"RERL" {
			let start = block + 4 + u32_at(data, block + 4)?;
			let length = u32_at(data, block + 8)?;
			return data.get(start..start.checked_add(length)?);
		}
	}
	None
}

/// `entries: u32, count: u32`, then `id: u64, name: i64` for each entry.
fn read_references(block: &[u8]) -> Option<Vec<String>> {
	let entries = u32_at(block, 0)?;
	let count = u32_at(block, 4)?;
	let mut references = Vec::new();
	for i in 0..count {
		let field = entries + i * 16 + 8;
		let offset = i64::from_le_bytes(block.get(field..field + 8)?.try_into().ok()?);
		let name = block.get(usize::try_from(i64::try_from(field).ok()?.checked_add(offset)?).ok()?..)?;
		let end = name.iter().position(|byte| *byte == 0)?;
		references.push(std::str::from_utf8(&name[..end]).ok()?.to_lowercase());
	}
	Some(references)
}

fn u32_at(data: &[u8], position: usize) -> Option<usize> {
	let bytes = data.get(position..position.checked_add(4)?)?;
	Some(u32::from_le_bytes(bytes.try_into().ok()?) as usize)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::testing::compiled;

	#[test]
	fn lists_the_references() {
		let data = compiled(&["shaders/complex.shader", "Materials/a_png_bceac246.generated.vtex"]);
		assert_eq!(references(&data), ["shaders/complex.shader", "materials/a_png_bceac246.generated.vtex"]);
		assert!(references(&compiled(&[])).is_empty());
	}

	#[test]
	fn survives_damaged_files() {
		let data = compiled(&["a.vmat", "b.vtex"]);
		for length in 0..data.len() {
			references(&data[..length]);
		}
		for position in 0..data.len() {
			for value in [0x00, 0x7f, 0x80, 0xff] {
				let mut damaged = data.clone();
				damaged[position] = value;
				references(&damaged);
			}
		}
		assert!(references(b"{ \"text\": true }").is_empty());
	}
}
