// Shared reader for the reflection V-buffer family. u254 and the instance arrays
// keep their original binding and ownership. Low address bits are available
// because every payload and triangle begins on a dword boundary.
uint rt_triangle(uint copy, uint geometry, uint primitive)
{
    if (copy == RT_NONE)
        return RT_NONE;
    uint header = rt_pool.Load(copy);
#if defined(LARP_RT_INDEXED)
    if ((header & 0x80000000u) != 0u)
    {
        if (geometry >= (header & 0x7fffffffu))
            return RT_NONE;
        uint2 entry = rt_pool.Load2(copy + 4u + 8u * geometry);
        if (primitive >= entry.y)
            return RT_NONE;
        return copy + entry.x + primitive * ((entry.x & 1u) != 0u ? 12u : 36u);
    }
#endif
    if (geometry >= header)
        return RT_NONE;
    uint2 first = rt_pool.Load2(copy + 4u + 4u * geometry);
    if (primitive >= first.y - first.x)
        return RT_NONE;
    return copy + 4u * (header + 2u) + 36u * (first.x + primitive);
}

#if defined(LARP_RT_INDEXED)
uint rt_corner_address(uint record, uint offset)
{
    if ((record & 1u) == 0u)
        return record + offset;
    uint address = record & ~1u;
    return address - rt_pool.Load(address + offset / 3u);
}
#define rt_vertex(triangle, offset) rt_pool.Load3(rt_corner_address(triangle, offset))
#else
#define rt_vertex(triangle, offset) rt_pool.Load3((triangle) + (offset))
#endif

// In the optional rendering mode keep nearby reflections and shorten the
// search for distant hits. Distances are in the original ray parameter's units.
#if defined(LARP_RT_SHORT_REFLECTIONS)
#define rt_reflection_limit(tmax) min(tmax, 96.0f)
#else
#define rt_reflection_limit(tmax) (tmax)
#endif

#if defined(LARP_RT_INDEXED)
#define RT_LOAD_COMPONENTS(out_x, out_y, out_z, triangle, offset) \
    uint3 out_x##_position = rt_vertex(triangle, offset); \
    uint out_x = out_x##_position.x; uint out_y = out_x##_position.y; uint out_z = out_x##_position.z
#define rt_vertex_scalar(triangle, offset) rt_vertex(triangle, offset)
#else
#define RT_LOAD_COMPONENTS(out_x, out_y, out_z, triangle, offset) \
    uint out_x = rt_pool.Load((triangle) + (offset)); \
    uint out_y = rt_pool.Load((triangle) + (offset) + 4u); \
    uint out_z = rt_pool.Load((triangle) + (offset) + 8u)
#define rt_vertex_scalar(triangle, offset) \
    uint3(rt_pool.Load((triangle) + (offset)), rt_pool.Load((triangle) + (offset) + 4u), rt_pool.Load((triangle) + (offset) + 8u))
#endif
