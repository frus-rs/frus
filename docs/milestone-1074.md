# Milestone 1074: wgpu 31

## Objective

`naga`, which checks the custom shaders, was to go to 31 while `wgpu` stayed at 30. Each application then
had two of them: 0.43 MB more for the web and 0.6 MB for Android, over both size budgets.

## Decision

- **`wgpu` and `naga` go together.** Only `frus-gpu` and `frus-glyphon` use `wgpu`, so nothing else holds
  it back, and there is one `naga` again.
- `wgpu` is frus's own public name (`frus::wgpu`): the changelog says what an application that draws with
  it has to change.
- What changed underneath and was looked at: frus binds textures of two dimensions and one layer only,
  whose view OpenGL ES still works out by itself; it already asks for a premultiplied window first, which
  is now what Metal offers; it keeps no view of a mapped buffer while it submits.
