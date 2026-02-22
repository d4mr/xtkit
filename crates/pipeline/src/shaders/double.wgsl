// Hello-compute: doubles every element in a u32 buffer.
//
// Dispatch with ceil(len / 256) workgroups.
// Each invocation handles one element.

@group(0) @binding(0)
var<storage, read_write> data: array<u32>;

@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = gid.x;
    if idx < arrayLength(&data) {
        data[idx] = data[idx] * 2u;
    }
}
