/** Utilidades mínimas de WebGL2. */

export type GL = WebGL2RenderingContext

export class SceneError extends Error {}

export function createContext(canvas: HTMLCanvasElement): GL {
  const gl = canvas.getContext('webgl2', {
    alpha: false,
    antialias: false,
    depth: false,
    stencil: false,
    powerPreference: 'high-performance',
    preserveDrawingBuffer: false,
  })
  if (!gl) throw new SceneError('Este PC não oferece WebGL 2. Atualize o driver de vídeo.')
  return gl
}

/** Nome da GPU em uso, como o driver informa. */
export function rendererName(gl: GL): string {
  const ext = gl.getExtension('WEBGL_debug_renderer_info')
  return String(gl.getParameter(ext ? ext.UNMASKED_RENDERER_WEBGL : gl.RENDERER))
}

export interface Program {
  use: () => void
  /** Localização de um uniform, com cache. */
  u: (name: string) => WebGLUniformLocation | null
  dispose: () => void
}

const HEAD = '#version 300 es\nprecision highp float;\nprecision highp int;\nprecision highp sampler2D;\nprecision highp usampler2D;\nprecision highp sampler2DShadow;\n'

/** Triângulo que cobre a tela inteira, sem buffers. */
export const FULLSCREEN = 'void main(){vec2 p=vec2((gl_VertexID<<1)&2,gl_VertexID&2);gl_Position=vec4(p*2.-1.,0.,1.);}'

/** Compila sem travar a página: o driver pode levar segundos em shaders pesados. */
export async function createProgram(gl: GL, vertex: string, fragment: string): Promise<Program> {
  const ext = gl.getExtension('KHR_parallel_shader_compile')
  const prog = gl.createProgram()
  const shaders = [
    [gl.VERTEX_SHADER, vertex],
    [gl.FRAGMENT_SHADER, fragment],
  ].map(([type, src]) => {
    const s = gl.createShader(type as number)
    if (!s) throw new SceneError('A GPU parou de responder.')
    gl.shaderSource(s, HEAD + (src as string))
    gl.compileShader(s)
    gl.attachShader(prog, s)
    return s
  })
  gl.linkProgram(prog)
  if (ext) {
    while (!gl.isContextLost() && !gl.getProgramParameter(prog, ext.COMPLETION_STATUS_KHR)) await new Promise((r) => setTimeout(r, 30))
  }
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS) && !gl.isContextLost()) {
    const log = shaders.map((s) => gl.getShaderInfoLog(s)).join('\n') + (gl.getProgramInfoLog(prog) ?? '')
    throw new SceneError(`O driver de vídeo recusou um shader. ${log.trim().slice(0, 300)}`)
  }
  for (const s of shaders) gl.deleteShader(s)
  const cache = new Map<string, WebGLUniformLocation | null>()
  return {
    use: () => gl.useProgram(prog),
    u: (name) => {
      let l = cache.get(name)
      if (l === undefined) {
        l = gl.getUniformLocation(prog, name)
        cache.set(name, l)
      }
      return l
    },
    dispose: () => gl.deleteProgram(prog),
  }
}

export interface Target {
  fbo: WebGLFramebuffer
  color: WebGLTexture
  width: number
  height: number
  dispose: () => void
}

/** Textura de cor com framebuffer. `depth` acrescenta um buffer de profundidade. */
export function createTarget(gl: GL, width: number, height: number, format: number = gl.RGBA16F, opts: { depth?: boolean; linear?: boolean } = {}): Target {
  const color = gl.createTexture()
  gl.bindTexture(gl.TEXTURE_2D, color)
  gl.texStorage2D(gl.TEXTURE_2D, 1, format, width, height)
  const f = opts.linear === false ? gl.NEAREST : gl.LINEAR
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, f)
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, f)
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
  const fbo = gl.createFramebuffer()
  gl.bindFramebuffer(gl.FRAMEBUFFER, fbo)
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, color, 0)
  let depth: WebGLRenderbuffer | null = null
  if (opts.depth) {
    depth = gl.createRenderbuffer()
    gl.bindRenderbuffer(gl.RENDERBUFFER, depth)
    gl.renderbufferStorage(gl.RENDERBUFFER, gl.DEPTH_COMPONENT24, width, height)
    gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, depth)
  }
  if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE && !gl.isContextLost()) {
    throw new SceneError('A GPU não aceitou o formato de imagem da cena.')
  }
  return {
    fbo,
    color,
    width,
    height,
    dispose: () => {
      gl.deleteFramebuffer(fbo)
      gl.deleteTexture(color)
      if (depth) gl.deleteRenderbuffer(depth)
    },
  }
}

export function bindTexture(gl: GL, unit: number, tex: WebGLTexture, loc: WebGLUniformLocation | null) {
  gl.activeTexture(gl.TEXTURE0 + unit)
  gl.bindTexture(gl.TEXTURE_2D, tex)
  gl.uniform1i(loc, unit)
}
