use std::{any::TypeId, ops::Deref};

use bit_set::BitSet;
use encase::{private::WriteInto, ShaderSize};
use wgpu::{Buffer, BufferDescriptor, BufferUsages, CommandEncoder, Device};

use crate::util::{
    iter::ExactSizerIterator,
    scatter_copy::{ScatterCopy, ScatterData},
};

pub struct FreelistDerivedBuffer {
    inner: Buffer,

    current_count: usize,
    reserved_count: usize,
    rounded_size: u64,
    stored_type: TypeId,

    /// Indices to update this frame.
    stale: BitSet,
}
impl FreelistDerivedBuffer {
    pub const STARTING_SIZE: usize = 16;
    pub const NEEDED_USAGES: BufferUsages =
        BufferUsages::STORAGE.union(BufferUsages::COPY_DST).union(BufferUsages::COPY_SRC);

    pub fn new<T>(device: &Device) -> Self
    where
        T: ShaderSize + WriteInto + 'static,
    {
        let rounded_size = T::METADATA.alignment().round_up(T::SHADER_SIZE.get());

        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("freelist buffer"),
            size: rounded_size * Self::STARTING_SIZE as u64,
            usage: Self::NEEDED_USAGES,
            mapped_at_creation: false,
        });

        Self {
            inner: buffer,

            current_count: Self::STARTING_SIZE,
            reserved_count: Self::STARTING_SIZE,
            rounded_size,
            stored_type: TypeId::of::<T>(),

            stale: BitSet::new(),
        }
    }

    pub fn use_index(&mut self, index: usize) {
        if index >= self.reserved_count {
            self.reserved_count = (index + 1).next_power_of_two();
        }

        self.stale.insert(index);
    }

    /// Drops an index from the stale buffer, the list marked for updating this frame.
    /// This is required when use_index was called in the same frame as something was dropped, to prevent updating
    /// an already removed element.
    pub fn drop_index(&mut self, index: usize) {
        self.stale.remove(index);
    }

    pub fn apply<T, F>(
        &mut self,
        device: &Device,
        encoder: &mut CommandEncoder,
        scatter: &ScatterCopy,
        mut get_value: F,
    ) where
        T: ShaderSize + WriteInto + 'static,
        F: FnMut(usize) -> T,
    {
        assert_eq!(self.stored_type, TypeId::of::<T>());

        if self.current_count != self.reserved_count {
            let new_buffer = device.create_buffer(&BufferDescriptor {
                label: Some("freelist buffer"),
                size: self.rounded_size * self.reserved_count as u64,
                usage: Self::NEEDED_USAGES,
                mapped_at_creation: false,
            });

            encoder.copy_buffer_to_buffer(
                &self.inner,
                0,
                &new_buffer,
                0,
                self.current_count as u64 * self.rounded_size,
            );

            self.inner = new_buffer;
            self.current_count = self.reserved_count;
        }

        let stale_count = self.stale.count();
        if stale_count == 0 {
            return;
        }

        let data = ExactSizerIterator::new(self.stale.iter(), stale_count).map(|idx| {
            let data = get_value(idx);
            ScatterData { word_offset: u32::try_from((idx as u64 * self.rounded_size) / 4).unwrap(), data }
        });

        scatter.execute_copy(device, encoder, &self.inner, data);
        self.stale.make_empty();
    }
}

impl Deref for FreelistDerivedBuffer {
    type Target = wgpu::Buffer;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

#[cfg(test)]
mod test {
    use super::FreelistDerivedBuffer;
    use crate::util::scatter_copy::ScatterCopy;

    /// Calls `change` on a new buffer and returns the indices that the next two applies update.
    fn updated_indices(change: impl FnOnce(&mut FreelistDerivedBuffer)) -> Option<[Vec<usize>; 2]> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(wgpu::util::initialize_adapter_from_env_or_default(&instance, None)).ok()?;
        let (device, _queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;

        let scatter = ScatterCopy::new(&device);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        let mut buffer = FreelistDerivedBuffer::new::<u32>(&device);

        change(&mut buffer);

        Some(std::array::from_fn(|_| {
            let mut updated = Vec::new();
            buffer.apply(&device, &mut encoder, &scatter, |idx| {
                updated.push(idx);
                idx as u32
            });
            updated
        }))
    }

    #[test]
    fn use_twice_updates_once() {
        let Some(updated) = updated_indices(|buffer| {
            buffer.use_index(3);
            buffer.use_index(1);
            buffer.use_index(3);
        }) else {
            return;
        };

        assert_eq!(updated, [vec![1, 3], vec![]]);
    }

    #[test]
    fn dropped_index_is_not_updated() {
        let last = FreelistDerivedBuffer::STARTING_SIZE * 4;

        let Some(updated) = updated_indices(|buffer| {
            buffer.use_index(0);
            buffer.use_index(last);
            buffer.drop_index(last);
            // Were never used.
            buffer.drop_index(1);
            buffer.drop_index(last * 4);
        }) else {
            return;
        };

        assert_eq!(updated, [vec![0], vec![]]);
    }

    #[test]
    fn dropped_index_is_used_again() {
        let Some(updated) = updated_indices(|buffer| {
            buffer.use_index(2);
            buffer.drop_index(2);
            buffer.use_index(2);
        }) else {
            return;
        };

        assert_eq!(updated, [vec![2], vec![]]);
    }
}
