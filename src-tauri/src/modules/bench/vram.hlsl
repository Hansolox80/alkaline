// Reads a whole block of video memory, as a language model does at each token. Windows compiles it when the test starts.
ByteAddressBuffer Source : register(t0);
RWByteAddressBuffer Target : register(u0);

// Each group reads 64 KB: 256 threads with 16 pieces of 16 bytes. Neighboring threads run together, so at each step they
// ask for neighboring pieces: that is how a card reads its memory in the fewest requests.
[numthreads(256, 1, 1)]
void read_all(uint3 group : SV_GroupID, uint3 thread : SV_GroupThreadID)
{
    uint4 all = 0;
    [unroll]
    for (uint i = 0; i < 16; i++)
        all ^= Source.Load4(((group.x * 16 + i) * 256 + thread.x) * 16);
    // It almost never happens, but neither the compiler nor the card know that, so they really have to read everything.
    if (all.x == 0x9E3779B9 && all.y == 0x7F4A7C15)
        Target.Store4(0, all);
}

uint4 scramble(uint4 x)
{
    x = (x ^ (x >> 16)) * 0x7FEB352D;
    x = (x ^ (x >> 15)) * 0x846CA68B;
    return x ^ (x >> 16);
}

// Numbers without a pattern. Some cards keep repeated ones in less space and would read them faster than the memory goes.
[numthreads(256, 1, 1)]
void fill(uint3 id : SV_DispatchThreadID)
{
    [unroll]
    for (uint i = 0; i < 16; i++)
    {
        uint at = id.x * 16 + i;
        Target.Store4(at * 16, scramble(at * 4 + uint4(1, 2, 3, 4)));
    }
}
