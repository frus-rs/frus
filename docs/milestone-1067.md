# Milestone 1067: compressed textures

## Objective

A widget that draws its own map or 3D scene holds hundreds of textures. In a compressed format they take 4 to 8 times
less of the GPU's memory and need no decoding. wgpu refuses such a texture unless the device was opened with the
feature for it, and frus opened its device with none.

## Decision

- **The device is opened with every family its GPU has**: BC, ETC2, ASTC, their slices of a volume, and ASTC's
  floating-point profile. A feature that is asked for costs nothing until a texture uses it.
- **`TextureCompression`** says which ones there are. `first_of(&formats)` picks the first that can be read, so an
  application writes its own order and ends it with a format that is not compressed.
- **`GpuPassContext::compression()`** asks the device in hand. **`frus::texture_compression()`** answers any thread,
  since the one that downloads tiles must know before the pass is drawn. It is `None` until the GPU is open.
- **The blocks are the application's.** No container is read and nothing is compressed or transcoded: tools for that exist,
  and which one is right depends on where the textures come from.

## Checks

A page with one pass per family. Each uploads real blocks, with a red first level and a blue second one.

| Where | BC | ETC2 | ASTC |
| --- | --- | --- | --- |
| Windows 11, Vulkan | drawn | drawn | drawn |
| Windows 11, Direct3D 12 | read | not read | not read |
| Windows 11, OpenGL | not read | read | read |
| Edge, WebGPU and WebGL 2 | drawn | not read | not read |
| Android 14 emulator, OpenGL ES | not read | drawn | drawn |
| Linux, software Vulkan | drawn | not read | not read |

"Drawn" means that the pixels were compared with the colours of the blocks. "Read" means that the texture was made and
drawn with no error, and the picture was not looked at.

`crates/frus-test/tests/gpu_compressed.rs` does the same for whatever the machine reads, and now runs in the GPU job with
the depth buffer's test, which ran nowhere on it.

## Not done

- A real phone. Its Vulkan device is opened by frus itself where it imports video frames without a copy; the features go
  through the same list there, but only an emulator with OpenGL ES was tried.
- macOS and iOS were not tried.
