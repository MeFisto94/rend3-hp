//! Writing [`encase`] types into mapped buffers.

use encase::internal::BufferMut;
use wgpu::WriteOnly;

/// Allows [`encase`] to write into a mapped buffer, which wgpu only hands out as write only memory.
pub struct WriteOnlyBuffer<'a>(pub WriteOnly<'a, [u8]>);

impl BufferMut for WriteOnlyBuffer<'_> {
    fn capacity(&self) -> usize {
        self.0.len()
    }

    fn write<const N: usize>(&mut self, offset: usize, val: &[u8; N]) {
        self.write_slice(offset, val);
    }

    fn write_slice(&mut self, offset: usize, val: &[u8]) {
        self.0.slice(offset..offset + val.len()).copy_from_slice(val);
    }
}
