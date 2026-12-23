import { bindTexture, createProgram, createTarget, FULLSCREEN, type GL, type Program, type Target } from './context'

/** Graphite torus with procedural relief, shadows, occlusion and reflection: almost only per-pixel math. */
const SCENE = `
uniform vec2 uRes;
uniform vec2 uJitter;
uniform float uTime;
uniform int uSteps;
uniform int uOctaves;
uniform int uShadow;
out vec4 o;

mat2 rot(float a) { float c = cos(a), s = sin(a); return mat2(c, -s, s, c); }

float hash(vec3 p) {
  p = fract(p * .1031);
  p += dot(p, p.zyx + 31.32);
  return fract((p.x + p.y) * p.z);
}

float noise(vec3 x) {
  vec3 i = floor(x), f = fract(x);
  f = f * f * f * (f * (f * 6. - 15.) + 10.);
  vec2 e = vec2(0., 1.);
  return mix(mix(mix(hash(i), hash(i + e.yxx), f.x), mix(hash(i + e.xyx), hash(i + e.yyx), f.x), f.y),
             mix(mix(hash(i + e.xxy), hash(i + e.yxy), f.x), mix(hash(i + e.xyy), hash(i + e.yyy), f.x), f.y), f.z);
}

float fbm(vec3 p) {
  float v = 0., a = .5;
  for (int i = 0; i < uOctaves; i++) {
    v += a * noise(p);
    p = p.yzx * 2.03 + 7.1;
    a *= .5;
  }
  return v;
}

const float FLOOR = -1.62;

vec3 local(vec3 p) {
  p.yz *= rot(1.02 + .22 * sin(uTime * .23));
  p.xz *= rot(uTime * .32);
  return p;
}

float torus(vec3 p) {
  vec3 q = local(p);
  float ring = length(q.xz) - 1.2;
  float bound = length(vec2(ring, q.y)) - .62;
  if (bound > .12) return bound;
  float a = atan(q.z, q.x), b = atan(q.y, ring);
  float fin = smoothstep(-.35, .75, sin(a * 26. + b * 2.));
  float d = length(vec2(ring, q.y)) - .47 - .055 * fin;
  d -= .075 * (fbm(q * 5.5) - .5);
  return d * .62;
}

float map(vec3 p) { return min(torus(p), p.y - FLOOR); }

vec3 normal(vec3 p, float e) {
  vec2 k = vec2(1., -1.);
  return normalize(k.xyy * map(p + k.xyy * e) + k.yyx * map(p + k.yyx * e) + k.yxy * map(p + k.yxy * e) + k.xxx * map(p + k.xxx * e));
}

float march(vec3 ro, vec3 rd, int steps, float far) {
  float t = 0.;
  for (int i = 0; i < steps; i++) {
    float d = map(ro + rd * t);
    if (d < .0007 * (1. + t)) return t;
    t += d;
    if (t > far) break;
  }
  return -1.;
}

float shadow(vec3 ro, vec3 rd) {
  float r = 1., t = .03;
  for (int i = 0; i < uShadow; i++) {
    float d = map(ro + rd * t);
    r = min(r, 9. * d / t);
    t += clamp(d, .015, .25);
    if (r < .005 || t > 5.) break;
  }
  return clamp(r, 0., 1.);
}

float occlusion(vec3 p, vec3 n) {
  float s = 0., w = 1.;
  for (int i = 1; i <= 5; i++) {
    float h = .055 * float(i);
    s += (h - map(p + n * h)) * w;
    w *= .72;
  }
  return clamp(1. - 2.1 * s, 0., 1.);
}

const vec3 KEY = normalize(vec3(-.55, .8, .45));
const vec3 RIM = normalize(vec3(.75, .25, -.7));

/** Studio backdrop: almost black, with a soft glow behind the object. */
vec3 backdrop(vec3 d) {
  float g = exp(-7. * (d.x * d.x + (d.y - .1) * (d.y - .1)));
  return mix(vec3(.0085, .0095, .011), vec3(.036, .039, .045), g);
}

/** What the reflections see: the backdrop and the two lights. */
vec3 studio(vec3 d) {
  return backdrop(d) + vec3(1.7, 1.75, 1.82) * pow(max(dot(d, KEY), 0.), 28.) + vec3(.6, .66, .74) * pow(max(dot(d, RIM), 0.), 14.);
}

vec3 shade(vec3 p, vec3 n, vec3 v, bool ground, float sh, float ao) {
  float k = max(dot(n, KEY), 0.) * sh;
  float r = pow(max(dot(n, RIM), 0.), 1.5);
  float fres = pow(1. - max(dot(n, v), 0.), 5.);
  vec3 h = normalize(KEY + v);
  float rough = ground ? .5 : .32;
  float spec = pow(max(dot(n, h), 0.), 2. / (rough * rough * rough)) * k * 2.2;
  vec3 base = ground ? vec3(.021, .0225, .025) : vec3(.13, .136, .146) * (.7 + .6 * fbm(local(p) * 9.));
  vec3 amb = vec3(.2, .212, .235) * (.5 + .5 * n.y) + .04;
  return base * (amb * ao + 2.6 * k + 1.5 * r * ao) + spec * (ground ? .02 : .45) + fres * .06 * ao;
}

void main() {
  vec2 uv = (2. * (gl_FragCoord.xy + uJitter) - uRes) / uRes.y;
  vec3 ro = vec3(0., .75, 5.1);
  vec3 f = normalize(vec3(0., -.06, 0.) - ro), s = normalize(cross(f, vec3(0., 1., 0.))), u = cross(s, f);
  vec3 rd = normalize(uv.x * s + uv.y * u + 2.35 * f);
  vec3 col = vec3(0.);
  float weight = 1.;
  for (int bounce = 0; bounce < 2; bounce++) {
    float t = march(ro, rd, bounce == 0 ? uSteps : uSteps / 2, 14.);
    if (t < 0.) { col += weight * (bounce == 0 ? backdrop(rd) : studio(rd)); break; }
    vec3 p = ro + rd * t;
    bool ground = p.y - FLOOR < torus(p);
    vec3 n = ground ? vec3(0., 1., 0.) : normal(p, .0012 * (1. + t * .4));
    float ao = occlusion(p, n);
    float sh = shadow(p + n * .006, KEY);
    vec3 c = shade(p, n, -rd, ground, sh, ao);
    // The floor dissolves into the backdrop with distance.
    float near = ground ? exp(-.05 * dot(p.xz, p.xz)) : 1.;
    c = mix(backdrop(rd), c, near);
    float fres = mix(ground ? .05 : .14, 1., pow(1. - max(dot(n, -rd), 0.), 5.));
    col += weight * c;
    weight *= fres * ao * near;
    ro = p + n * .008;
    rd = reflect(rd, n);
  }
  o = vec4(col, 1.);
}`

const PRESENT = `
uniform sampler2D uImage;
uniform vec2 uRes;
uniform float uWeight;
out vec4 o;
vec3 tone(vec3 x) { return clamp(x * (2.51 * x + .03) / (x * (2.43 * x + .59) + .14), 0., 1.); }
void main() {
  vec2 uv = gl_FragCoord.xy / uRes;
  vec3 c = tone(texture(uImage, uv).rgb * uWeight * 1.05);
  c = pow(c, vec3(1. / 2.2));
  vec2 q = uv - .5;
  c *= 1. - .45 * dot(q, q);
  // Minimal dithering, so that the dark tones don't form bands.
  c += (fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453) - .5) / 255.;
  o = vec4(c, 1.);
}`

const halton = (i: number, b: number) => {
  let f = 1
  let r = 0
  for (let n = i; n > 0; n = Math.floor(n / b)) {
    f /= b
    r += f * (n % b)
  }
  return r
}

const TARGET_MS = 16
const MAX_PASSES = 64

/** New number of layers and scale for the next adjustment, from the average time per frame. */
export function adapt(ms: number, passes: number, scale: number): { passes: number; scale: number } {
  // Changes little by little: too large a jump could hold the GPU for seconds and reset the driver.
  const ratio = Math.min(2, Math.max(0.4, TARGET_MS / ms))
  const next = Math.round(passes * ratio)
  if (next < 1 || (passes === 1 && ratio < 0.75)) return { passes: 1, scale: Math.max(0.2, scale * Math.max(0.7, Math.sqrt(ratio))) }
  if (scale < 1 && ratio > 1.2) return { passes, scale: Math.min(1, scale * Math.min(1.4, Math.sqrt(ratio))) }
  return { passes: Math.min(MAX_PASSES, Math.max(1, next)), scale }
}

/**
 * Maximum GPU load. Each frame adds up several full images of the scene with small offsets, which also smooths the
 * edges. The amount adjusts itself so that each frame takes about 16 ms on any card.
 */
export class Torus {
  private passes = 1
  private scale = 0.3
  private targets: [Target, Target] | null = null
  private front = 0
  private weight = 1
  private frame = 0
  private acc = { ms: 0, n: 0 }

  private constructor(
    private readonly gl: GL,
    private readonly scene: Program,
    private readonly present: Program,
    private width: number,
    private height: number,
  ) {}

  static async create(gl: GL, width: number, height: number): Promise<Torus> {
    const [scene, present] = await Promise.all([createProgram(gl, FULLSCREEN, SCENE), createProgram(gl, FULLSCREEN, PRESENT)])
    return new Torus(gl, scene, present, width, height)
  }

  resize(width: number, height: number) {
    this.width = width
    this.height = height
    this.free()
  }

  private free() {
    this.targets?.forEach((t) => t.dispose())
    this.targets = null
  }

  draw(time: number) {
    const { gl } = this
    this.targets ??= [0, 1].map(() => createTarget(gl, Math.max(64, Math.round(this.width * this.scale)), Math.max(64, Math.round(this.height * this.scale)))) as [Target, Target]
    const t = this.targets[1 - this.front]!
    gl.bindFramebuffer(gl.FRAMEBUFFER, t.fbo)
    gl.viewport(0, 0, t.width, t.height)
    this.scene.use()
    gl.uniform2f(this.scene.u('uRes'), t.width, t.height)
    gl.uniform1f(this.scene.u('uTime'), time)
    gl.uniform1i(this.scene.u('uSteps'), 96)
    gl.uniform1i(this.scene.u('uOctaves'), 5)
    gl.uniform1i(this.scene.u('uShadow'), 28)
    gl.enable(gl.BLEND)
    gl.blendFunc(gl.ONE, gl.ONE)
    gl.clearColor(0, 0, 0, 0)
    gl.clear(gl.COLOR_BUFFER_BIT)
    for (let i = 0; i < this.passes; i++) {
      const k = (this.frame++ % 64) + 1
      gl.uniform2f(this.scene.u('uJitter'), halton(k, 2) - 0.5, halton(k, 3) - 0.5)
      gl.drawArrays(gl.TRIANGLES, 0, 3)
      // Submits in parts: commands that are too long would freeze the rest of the screen.
      if (i % 4 === 3) gl.flush()
    }
    gl.disable(gl.BLEND)
    this.weight = 1 / this.passes
    this.front = 1 - this.front
  }

  /** Copies the last frame to the window. */
  show() {
    const { gl } = this
    const t = this.targets?.[this.front]
    if (!t) return
    gl.bindFramebuffer(gl.FRAMEBUFFER, null)
    gl.viewport(0, 0, this.width, this.height)
    gl.disable(gl.BLEND)
    this.present.use()
    bindTexture(gl, 0, t.color, this.present.u('uImage'))
    gl.uniform2f(this.present.u('uRes'), this.width, this.height)
    gl.uniform1f(this.present.u('uWeight'), this.weight)
    gl.drawArrays(gl.TRIANGLES, 0, 3)
  }

  /** Reports the time of a finished frame and adjusts the load every few frames. */
  measured(ms: number) {
    this.acc.ms += ms
    this.acc.n++
    if (this.acc.n < 8 && this.acc.ms < 400) return
    const { passes, scale } = adapt(this.acc.ms / this.acc.n, this.passes, this.scale)
    this.acc = { ms: 0, n: 0 }
    this.passes = passes
    if (scale !== this.scale) {
      this.scale = scale
      this.free()
    }
  }

  get load() {
    return { passes: this.passes, scale: this.scale }
  }
}
