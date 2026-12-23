import { createProgram, createTarget, FULLSCREEN, type GL, type Program, type Target } from './context'

/**
 * Checks the calculations of the GPU. The shader uses only integers and floating-point numbers with small whole
 * values: the result is exact on any GPU, and any difference from the value calculated here is a hardware error.
 */
const CELL = 64
const SIZE = 512
const ROUNDS = 1024
const SALTS = 4

const FRAGMENT = `
uniform int uRounds;
uniform uint uSalt;
out uvec4 o;
void main() {
  uvec2 c = uvec2(gl_FragCoord.xy) % ${CELL}u;
  uint x = c.x + c.y * ${CELL}u + uSalt * ${CELL * CELL}u + 1u;
  uint y = x * 2654435761u;
  float f = float(x % 4093u);
  float g = float(y % 4091u);
  for (int i = 0; i < uRounds; i++) {
    x ^= x << 13; x ^= x >> 17; x ^= x << 5;
    y = y * 1664525u + x;
    f = f * 1021.0 + 17.0;
    f -= 4093.0 * floor(f / 4093.0);
    f = f >= 4093.0 ? f - 4093.0 : f;
    f = f < 0.0 ? f + 4093.0 : f;
    g = g * 787.0 + f;
    g -= 4091.0 * floor(g / 4091.0);
    g = g >= 4091.0 ? g - 4091.0 : g;
    g = g < 0.0 ? g + 4091.0 : g;
  }
  o = uvec4(x, y, uint(f), uint(g));
}`

/** The same calculation as the shader, done on the CPU. */
export function reference(salt: number, rounds = ROUNDS): Uint32Array {
  const out = new Uint32Array(CELL * CELL * 4)
  for (let i = 0; i < CELL * CELL; i++) {
    let x = (i + salt * CELL * CELL + 1) >>> 0
    let y = Math.imul(x, 2654435761) >>> 0
    let f = x % 4093
    let g = y % 4091
    for (let r = 0; r < rounds; r++) {
      x ^= x << 13
      x ^= x >>> 17
      x ^= x << 5
      y = (Math.imul(y, 1664525) + x) | 0
      f = (f * 1021 + 17) % 4093
      g = (g * 787 + f) % 4091
    }
    out.set([x >>> 0, y >>> 0, f, g], i * 4)
  }
  return out
}

/** How many points of the image read differ from the reference, repeated in blocks. */
export function mismatches(pixels: Uint32Array, ref: Uint32Array, size = SIZE): number {
  let bad = 0
  for (let y = 0; y < size; y++) {
    const row = (y % CELL) * CELL
    for (let x = 0; x < size; x++) {
      const p = (y * size + x) * 4
      const r = (row + (x % CELL)) * 4
      if (pixels[p] !== ref[r] || pixels[p + 1] !== ref[r + 1] || pixels[p + 2] !== ref[r + 2] || pixels[p + 3] !== ref[r + 3]) bad++
    }
  }
  return bad
}

export class Verifier {
  private readonly refs = Array.from({ length: SALTS }, (_, i) => reference(i))
  private readonly pixels = new Uint32Array(SIZE * SIZE * 4)
  private pending: { sync: WebGLSync; salt: number } | null = null
  private salt = 0
  checks = 0
  /** Checks with at least one wrong value. */
  errors = 0

  private constructor(
    private readonly gl: GL,
    private readonly prog: Program,
    private readonly target: Target,
    private readonly pbo: WebGLBuffer,
  ) {}

  static async create(gl: GL): Promise<Verifier> {
    const prog = await createProgram(gl, FULLSCREEN, FRAGMENT)
    const target = createTarget(gl, SIZE, SIZE, gl.RGBA32UI, { linear: false })
    const pbo = gl.createBuffer()
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, pbo)
    gl.bufferData(gl.PIXEL_PACK_BUFFER, SIZE * SIZE * 16, gl.STREAM_READ)
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null)
    return new Verifier(gl, prog, target, pbo)
  }

  /** Asks the GPU for a check. The answer is read later in `poll`, without holding up the drawing. */
  request() {
    const { gl } = this
    if (this.pending) return
    const salt = this.salt++ % SALTS
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.target.fbo)
    gl.viewport(0, 0, SIZE, SIZE)
    gl.disable(gl.BLEND)
    this.prog.use()
    gl.uniform1i(this.prog.u('uRounds'), ROUNDS)
    gl.uniform1ui(this.prog.u('uSalt'), salt)
    gl.drawArrays(gl.TRIANGLES, 0, 3)
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, this.pbo)
    gl.readPixels(0, 0, SIZE, SIZE, gl.RGBA_INTEGER, gl.UNSIGNED_INT, 0)
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null)
    const sync = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0)
    if (sync) this.pending = { sync, salt }
  }

  poll() {
    const { gl, pending } = this
    if (!pending || gl.getSyncParameter(pending.sync, gl.SYNC_STATUS) !== gl.SIGNALED) return
    gl.deleteSync(pending.sync)
    this.pending = null
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, this.pbo)
    gl.getBufferSubData(gl.PIXEL_PACK_BUFFER, 0, this.pixels)
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null)
    // A lost context returns zeros: it isn't a calculation error, and the driver crash is reported separately.
    if (gl.isContextLost()) return
    this.checks++
    if (mismatches(this.pixels, this.refs[pending.salt]!)) this.errors++
  }
}
