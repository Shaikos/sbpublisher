use std::io::Write;

use byteorder::WriteBytesExt;

pub trait NTStringWriter: Write {
	fn write_nt_string<S: AsRef<str>>(&mut self, str: S) -> Result<(), std::io::Error> {
		self.write_all(str.as_ref().as_bytes())?;
		self.write_u8(0)?;
		Ok(())
	}
}
impl NTStringWriter for Vec<u8> {}
