pub(crate) fn upload_buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    contents: &[u8],
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    // create_buffer_init はデバイス喪失時に無効なバッファをマップして panic する。
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: contents.len() as u64,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&buffer, 0, contents);
    crate::render_stats::record_buffer_created(contents.len() as u64);
    crate::render_stats::record_write_buffer(contents.len() as u64);
    buffer
}
