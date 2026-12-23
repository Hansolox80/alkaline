import { t } from '@/i18n'
import type { BenchQuality } from '@/types/ipc'
import { bindTexture, createProgram, createTarget, FULLSCREEN, SceneError, type GL, type Program, type Target } from './context'
import { blade, gear, lathe, type Mesh } from './mesh'

/** What changes from one quality to another. */
interface Preset {
  /** Segments of the curves, relative to high quality. */
  detail: number
  /** Blades in each turbine stage, relative to high quality. */
  crowd: number
  shadow: number
  shadowTaps: number
  lights: number
  msaa: number
  /** Scale of the reflection on the floor; 0 turns it off. */
  mirror: number
  bloom: boolean
}

const PRESETS: Record<BenchQuality, Preset> = {
  low: { detail: 0.4, crowd: 0.6, shadow: 1024, shadowTaps: 4, lights: 2, msaa: 0, mirror: 0, bloom: false },
  medium: { detail: 0.7, crowd: 0.8, shadow: 2048, shadowTaps: 9, lights: 5, msaa: 2, mirror: 0, bloom: true },
  high: { detail: 1, crowd: 1, shadow: 4096, shadowTaps: 20, lights: 10, msaa: 4, mirror: 0.5, bloom: true },
  ultra: { detail: 1.8, crowd: 1.35, shadow: 4096, shadowTaps: 40, lights: 20, msaa: 8, mirror: 1, bloom: true },
}

const FLOOR = -2.35
const STRIDE = 20

const SPIN = `
vec3 spin(vec3 p, float a) { float c = cos(a), s = sin(a); return vec3(p.x, c * p.y - s * p.z, s * p.y + c * p.z); }
`

/** Each part spins around an axis parallel to X, at its own speed. */
const VERTEX = `
layout(location=0) in vec3 aPos;
layout(location=1) in vec3 aNormal;
layout(location=2) in vec4 aM0;
layout(location=3) in vec4 aM1;
layout(location=4) in vec4 aM2;
layout(location=5) in vec4 aSpin;
layout(location=6) in vec4 aLook;
uniform mat4 uView;
uniform float uTime;
uniform float uFlip;
uniform float uFloor;
out vec3 vPos;
out vec3 vNormal;
out vec3 vLocal;
flat out vec4 vLook;
${SPIN}
void main() {
  float a = aSpin.z * uTime + aSpin.w;
  vec4 p = vec4(aPos, 1.);
  vec3 w = spin(vec3(dot(aM0, p), dot(aM1, p), dot(aM2, p)), a) + vec3(0., aSpin.xy);
  // The matrix has no uneven scale that matters for the light: the normal uses the same transform.
  vec3 n = spin(vec3(dot(aM0.xyz, aNormal), dot(aM1.xyz, aNormal), dot(aM2.xyz, aNormal)), a);
  if (uFlip < 0.) { w.y = 2. * uFloor - w.y; n.y = -n.y; }
  vPos = w;
  vNormal = n;
  vLocal = aPos;
  vLook = aLook;
  gl_Position = uView * vec4(w, 1.);
}
`

const COMMON = `
const float PI = 3.14159265;

float hash(vec3 p) { p = fract(p * .1031); p += dot(p, p.zyx + 31.32); return fract((p.x + p.y) * p.z); }

float noise(vec3 x) {
  vec3 i = floor(x), f = fract(x);
  f = f * f * (3. - 2. * f);
  vec2 e = vec2(0., 1.);
  return mix(mix(mix(hash(i), hash(i + e.yxx), f.x), mix(hash(i + e.xyx), hash(i + e.yyx), f.x), f.y),
             mix(mix(hash(i + e.xxy), hash(i + e.yxy), f.x), mix(hash(i + e.xyy), hash(i + e.yyy), f.x), f.y), f.z);
}

/** Rectangular studio light. The roughness of the surface blurs its edges. */
float panel(vec3 d, vec3 c, vec3 u, vec3 v, vec2 size, float blur) {
  vec3 n = normalize(cross(u, v));
  float k = dot(d, n) * sign(dot(c, n));
  if (k <= .001) return 0.;
  vec3 h = d * abs(dot(c, n)) / k - c;
  vec2 q = abs(vec2(dot(h, u), dot(h, v)));
  float w = .06 + blur * 4.5;
  vec2 e = smoothstep(size + w, size - w, q);
  return e.x * e.y;
}

vec3 studio(vec3 d, float rough) {
  float b = rough * rough;
  vec3 c = mix(vec3(.010, .011, .013), vec3(.055, .058, .063), smoothstep(-.3, 1., d.y));
  c += vec3(2.9) * panel(d, vec3(0., 7., 1.), vec3(1., 0., 0.), vec3(0., 0., 1.), vec2(5.5, 1.5), b);
  c += vec3(1.5, 1.53, 1.58) * panel(d, vec3(-7.5, 2.6, 3.5), vec3(.42, 0., .91), vec3(0., 1., 0.), vec2(1.1, 3.), b);
  c += vec3(1.02, 1., .96) * panel(d, vec3(8., 1.8, 2.), vec3(-.3, 0., .95), vec3(0., 1., 0.), vec2(.7, 2.6), b);
  c += vec3(.75) * panel(d, vec3(0., 3.2, -9.), vec3(1., 0., 0.), vec3(0., 1., 0.), vec2(6., .35), b);
  return c;
}
`

const FRAGMENT = `
in vec3 vPos;
in vec3 vNormal;
in vec3 vLocal;
flat in vec4 vLook;
uniform vec3 uEye;
uniform vec3 uSun;
uniform mat4 uSunView;
uniform highp sampler2DShadow uShadow;
uniform float uTexel;
uniform float uFlip;
uniform float uFloor;
uniform vec4 uLights[24];
out vec4 o;
${COMMON}
float shadow(vec3 p, vec3 n) {
  vec4 q = uSunView * vec4(p + n * .012, 1.);
  vec3 c = q.xyz / q.w * .5 + .5;
  if (any(lessThan(c, vec3(0.))) || any(greaterThan(c, vec3(1.)))) return 1.;
  float turn = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(.06711056, .00583715)))) * 2. * PI;
  float s = 0.;
  for (int i = 0; i < TAPS; i++) {
    float r = sqrt((float(i) + .5) / float(TAPS)), a = float(i) * 2.39996 + turn;
    s += texture(uShadow, vec3(c.xy + vec2(cos(a), sin(a)) * r * uTexel * 5., c.z - .0007));
  }
  return s / float(TAPS);
}

vec3 brdf(vec3 n, vec3 v, vec3 l, vec3 base, float metal, float rough) {
  vec3 h = normalize(v + l);
  float nl = max(dot(n, l), 0.), nv = max(dot(n, v), 1e-3), nh = max(dot(n, h), 0.), vh = max(dot(v, h), 0.);
  float a = rough * rough, a2 = a * a;
  float d = nh * nh * (a2 - 1.) + 1.;
  float D = a2 / (PI * d * d);
  float k = a * .5;
  float G = 1. / ((nv * (1. - k) + k) * (nl * (1. - k) + k) * 4.);
  vec3 F0 = mix(vec3(.04), base, metal);
  vec3 F = F0 + (1. - F0) * pow(1. - vh, 5.);
  return ((1. - F) * (1. - metal) * base / PI + D * G * F) * nl;
}

void main() {
  // In the reflection, whatever is below the floor doesn't exist.
  if (uFlip < 0. && vPos.y > uFloor) discard;
  vec3 n = normalize(vNormal), v = normalize(uEye - vPos);
  if (dot(n, v) < 0.) n = -n;
  float grain = noise(vLocal * vec3(190., 34., 34.)) * .6 + noise(vLocal * 9.) * .4;
  float rough = clamp(vLook.z * (.72 + .56 * grain), .05, 1.);
  vec3 base = vec3(vLook.x) * (.93 + .14 * grain) * vec3(.985, .995, 1.01);
  float metal = vLook.y;
  // The parts closest to the shaft receive less ambient light.
  float open = smoothstep(.1, 1.9, length(vPos.yz)) * .55 + .45;
  vec3 r = reflect(-v, n);
  float nv = max(dot(n, v), 0.);
  vec3 F0 = mix(vec3(.04), base, metal);
  vec3 F = F0 + (max(vec3(1. - rough), F0) - F0) * pow(1. - nv, 5.);
  vec3 c = studio(r, rough) * F * open;
  c += studio(n, 1.) * base * (1. - metal) * open;
  c += brdf(n, v, uSun, base, metal, rough) * 5.2 * shadow(vPos, n);
  for (int i = 0; i < LIGHTS; i++) {
    vec3 l = uLights[i].xyz - vPos;
    float d2 = dot(l, l);
    c += brdf(n, v, l / sqrt(d2), base, metal, max(rough, .12)) * uLights[i].w / (d2 + .08);
  }
  c += vLook.w * vec3(1.);
  float fog = exp(-max(0., length(uEye - vPos) - 9.) * .05);
  o = vec4(mix(vec3(.016, .018, .021), c, fog), 1.);
}
`

/** Polished floor: shadow, reflection of the studio and, at the high qualities, reflection of the machine itself. */
const GROUND_VERTEX = `
uniform mat4 uView;
uniform float uFloor;
out vec3 vPos;
void main() {
  vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2) * 2. - 1.;
  vPos = vec3(p.x * 40., uFloor, p.y * 40.);
  gl_Position = uView * vec4(vPos, 1.);
}
`
const GROUND = `
in vec3 vPos;
uniform vec3 uEye;
uniform vec3 uSun;
uniform mat4 uSunView;
uniform highp sampler2DShadow uShadow;
uniform sampler2D uMirror;
uniform vec2 uRes;
uniform float uHasMirror;
uniform float uTexel;
uniform vec4 uLights[24];
out vec4 o;
${COMMON}
void main() {
  vec3 v = normalize(uEye - vPos);
  float g = noise(vPos * vec3(3., 1., 3.)) * .7 + noise(vPos * vec3(41., 1., 41.)) * .3;
  float rough = .3 + .08 * g;
  vec3 n = normalize(vec3((noise(vPos * 9.) - .5) * .006, 1., (noise(vPos.zyx * 9.) - .5) * .006));
  vec4 q = uSunView * vec4(vPos, 1.);
  vec3 c = q.xyz / q.w * .5 + .5;
  float s = 0., turn = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(.06711056, .00583715)))) * 2. * PI;
  bool inside = all(greaterThan(c, vec3(0.))) && all(lessThan(c, vec3(1.)));
  for (int i = 0; i < TAPS; i++) {
    float r = sqrt((float(i) + .5) / float(TAPS)), a = float(i) * 2.39996 + turn;
    s += inside ? texture(uShadow, vec3(c.xy + vec2(cos(a), sin(a)) * r * uTexel * 14., c.z - .0007)) : 1.;
  }
  s /= float(TAPS);
  // Thin lines at every meter give the scene its scale.
  vec2 line = abs(fract(vPos.xz * .5) - .5) / fwidth(vPos.xz * .5);
  float grid = 1. - min(min(line.x, line.y), 1.);
  vec3 base = vec3(.045, .047, .05) * (.8 + .4 * g) + .02 * grid;
  vec3 col = base * (uSun.y * 5.2 / PI * s + .35);
  for (int i = 0; i < LIGHTS; i++) {
    vec3 l = uLights[i].xyz - vPos;
    float d2 = dot(l, l);
    col += base / PI * max(l.y, 0.) / sqrt(d2) * uLights[i].w / (d2 + .08);
  }
  float f = .04 + .96 * pow(1. - max(dot(n, v), 0.), 5.);
  vec3 refl = studio(reflect(-v, n), rough) * .4;
  if (uHasMirror > 0.) {
    vec2 uv = gl_FragCoord.xy / uRes + n.xz * 1.6;
    float d = .0016 + rough * .004;
    vec4 m = vec4(0.);
    for (int i = 0; i < 8; i++) {
      float a = float(i) * 2.39996 + turn;
      m += textureLod(uMirror, uv + vec2(cos(a), sin(a) * 1.8) * d * sqrt(float(i) + .5), 0.);
    }
    m /= 8.;
    refl = mix(refl, m.rgb, m.a);
  }
  col += refl * f * 2.2;
  float dist = length(vPos.xz);
  float fog = exp(-max(0., length(uEye - vPos) - 9.) * .05) * smoothstep(34., 8., dist);
  o = vec4(mix(vec3(.016, .018, .021), col, fog), 1.);
}
`

const DEPTH_VERTEX = `
layout(location=0) in vec3 aPos;
layout(location=2) in vec4 aM0;
layout(location=3) in vec4 aM1;
layout(location=4) in vec4 aM2;
layout(location=5) in vec4 aSpin;
uniform mat4 uView;
uniform float uTime;
${SPIN}
void main() {
  vec4 p = vec4(aPos, 1.);
  gl_Position = uView * vec4(spin(vec3(dot(aM0, p), dot(aM1, p), dot(aM2, p)), aSpin.z * uTime + aSpin.w) + vec3(0., aSpin.xy), 1.);
}
`

/** Downscale with a 13-sample filter; on the first pass, keeps only what is brighter than white. */
const DOWN = `
uniform sampler2D uTex;
uniform vec2 uTexel;
uniform float uFirst;
out vec4 o;
vec3 at(vec2 p) { return min(textureLod(uTex, p, 0.).rgb, vec3(24.)); }
void main() {
  vec2 p = gl_FragCoord.xy * 2. * uTexel;
  vec3 c = at(p) * .125;
  for (int i = 0; i < 4; i++) {
    vec2 d = vec2(float(i & 1), float(i >> 1)) * 2. - 1.;
    c += at(p + d * uTexel) * .125 + at(p + d * 2. * uTexel) * .03125 + at(p + (i < 2 ? vec2(d.x, 0.) : vec2(0., d.x)) * 2. * uTexel) * .0625;
  }
  if (uFirst > 0.) c *= smoothstep(.8, 2.4, max(c.r, max(c.g, c.b)));
  o = vec4(c, 1.);
}
`
const UP = `
uniform sampler2D uTex;
uniform vec2 uTexel;
out vec4 o;
void main() {
  vec2 p = gl_FragCoord.xy * .5 * uTexel;
  vec3 c = vec3(0.);
  for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++)
    c += textureLod(uTex, p + vec2(x, y) * uTexel, 0.).rgb * float((2 - abs(x)) * (2 - abs(y)));
  o = vec4(c / 16., 1.);
}
`
const FINISH = `
uniform sampler2D uTex;
uniform sampler2D uBloom;
uniform vec2 uRes;
uniform float uBloomGain;
out vec4 o;
void main() {
  vec2 uv = gl_FragCoord.xy / uRes;
  vec3 c = textureLod(uTex, uv, 0.).rgb;
  if (uBloomGain > 0.) c += textureLod(uBloom, uv, 0.).rgb * uBloomGain;
  vec2 q = uv - .5;
  c *= 1.12 * (1. - .75 * dot(q, q));
  c = (c * (2.51 * c + .03)) / (c * (2.43 * c + .59) + .14);
  c = pow(clamp(c, 0., 1.), vec3(1. / 2.2));
  o = vec4(c + (fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(.06711056, .00583715)))) - .5) / 255., 1.);
}
`
const SHOW = 'uniform sampler2D uTex;uniform vec2 uRes;out vec4 o;void main(){o=textureLod(uTex,gl_FragCoord.xy/uRes,0.);}'

type V3 = [number, number, number]
type Mat = Float32Array<ArrayBuffer>

function multiply(a: Mat, b: Mat): Mat {
  const o = new Float32Array(16)
  for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++) for (let k = 0; k < 4; k++) o[c * 4 + r]! += a[k * 4 + r]! * b[c * 4 + k]!
  return o
}

const sub = (a: V3, b: V3): V3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
const cross = (a: V3, b: V3): V3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
const dot = (a: V3, b: V3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
const unit = (a: V3): V3 => {
  const l = Math.hypot(...a)
  return [a[0] / l, a[1] / l, a[2] / l]
}

function lookAt(eye: V3, to: V3): Mat {
  const f = unit(sub(to, eye))
  const s = unit(cross(f, [0, 1, 0]))
  const u = cross(s, f)
  return new Float32Array([s[0], u[0], -f[0], 0, s[1], u[1], -f[1], 0, s[2], u[2], -f[2], 0, -dot(s, eye), -dot(u, eye), dot(f, eye), 1])
}

function perspective(fov: number, aspect: number, near: number, far: number): Mat {
  const f = 1 / Math.tan(fov / 2)
  return new Float32Array([f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + near) / (near - far), -1, 0, 0, (2 * far * near) / (near - far), 0])
}

function ortho(size: number, near: number, far: number): Mat {
  return new Float32Array([1 / size, 0, 0, 0, 0, 1 / size, 0, 0, 0, 0, -2 / (far - near), 0, 0, 0, -(far + near) / (far - near), 1])
}

/** Repeated part: 3×4 row-major matrix, spin (y, z, speed, phase) and look (tone, metal, roughness, own glow). */
interface Part {
  mesh: Mesh
  copies: number[][]
}

interface Place {
  /** Scale in x, y and z. */
  s?: V3
  /** Angle around the X axis, before the spin. */
  a?: number
  /** Position, in the spinning frame of reference. */
  p?: V3
  pivot?: [y: number, z: number]
  speed?: number
  phase?: number
  look: [tone: number, metal: number, rough: number, glow: number]
}

function place({ s = [1, 1, 1], a = 0, p = [0, 0, 0], pivot = [0, 0], speed = 0, phase = 0, look }: Place): number[] {
  const [c, k] = [Math.cos(a), Math.sin(a)]
  return [s[0], 0, 0, p[0], 0, c * s[1], -k * s[2], p[1], 0, k * s[1], c * s[2], p[2], ...pivot, speed, phase, ...look]
}

const STEEL: Place['look'] = [0.62, 1, 0.3, 0]
const DARK: Place['look'] = [0.2, 1, 0.38, 0]
const BRIGHT: Place['look'] = [0.82, 1, 0.16, 0]
const RUBBER: Place['look'] = [0.035, 0, 0.6, 0]

/** Builds the engine: six-stage turbine, open casing, shaft and gear train. */
export function machineParts(detail: number, crowd: number): Part[] {
  const seg = (n: number) => Math.max(8, Math.round(n * detail))
  const parts: Part[] = []
  const add = (mesh: Mesh, copies: Place[]) => parts.push({ mesh, copies: copies.map(place) })
  const turn = (n: number) => Array.from({ length: n }, (_, i) => (i / n) * 2 * Math.PI)

  // Stages: radius, position, number of blades and direction.
  const stages = Array.from({ length: 6 }, (_, i) => ({ x: -2.6 + i * 0.62, r: 1.62 - i * 0.135, blades: Math.round((26 + i * 5) * crowd), speed: (i % 2 ? -1 : 1) * (1.05 + i * 0.16) }))
  const wing = blade(seg(30), seg(26))
  add(
    wing,
    stages.flatMap(({ x, r, blades, speed }, k) => turn(blades).map((a) => ({ s: [0.52, r - 0.5, 0.52] as V3, a, p: [x, 0.5 * Math.cos(a), 0.5 * Math.sin(a)] as V3, speed, look: k % 2 ? DARK : STEEL }))),
  )
  // Hub of each stage.
  const hub = lathe([[-0.2, 0], [-0.2, 0.44], [-0.16, 0.5], [0.16, 0.5], [0.2, 0.44], [0.2, 0]], seg(96))
  add(hub, stages.map(({ x, speed }, k) => ({ p: [x, 0, 0], speed, look: k % 2 ? STEEL : DARK })))
  // Nose cone and shaft.
  const nose = Array.from({ length: seg(22) + 1 }, (_, i, l = seg(22)) => {
    const t = (i / l) * (Math.PI / 2)
    return [-0.95 * Math.cos(t), 0.5 * Math.sin(t)] as [number, number]
  })
  add(lathe(nose, seg(96)), [{ p: [-2.8, 0, 0], speed: 1.05, look: BRIGHT }])
  add(lathe([[-3, 0], [-3, 0.17], [3.4, 0.17], [3.4, 0.13], [3.7, 0.13], [3.7, 0]], seg(72)), [{ speed: 1.05, look: BRIGHT }])

  // Casing rings and stringers.
  const hoop = lathe([[-0.05, 1], [-0.05, 1.045], [-0.035, 1.06], [0.035, 1.06], [0.05, 1.045], [0.05, 1], [-0.05, 1]], seg(200))
  const hoops = [...stages.map((s) => ({ x: s.x + 0.31, r: s.r + 0.08 })), { x: -2.96, r: 1.7 }, { x: 0.76, r: 1.7 }]
  add(hoop, hoops.map(({ x, r }) => ({ s: [1, r, r], p: [x, 0, 0], look: DARK })))
  const bar = lathe([[0, 0], [0, 0.03], [1, 0.03], [1, 0]], seg(20))
  add(bar, turn(12).map((a) => ({ s: [3.75, 1, 1], a, p: [-2.98, 1.66 * Math.cos(a + 0.13), 1.66 * Math.sin(a + 0.13)], look: STEEL })))
  // Ring bolts.
  const bolt = lathe([[-0.045, 0], [-0.045, 0.034], [-0.035, 0.04], [0.035, 0.04], [0.045, 0.034], [0.045, 0]], 6, true)
  add(bolt, hoops.flatMap(({ x, r }) => turn(Math.round(36 * crowd)).map((a) => ({ s: [1.7, 1, 1] as V3, p: [x, r * 1.03 * Math.cos(a), r * 1.03 * Math.sin(a)] as V3, look: BRIGHT }))))

  // Gear train. Teeth: 36, 24, 18; the module is the same, so they mesh.
  const pitch = 0.0305
  const train: { teeth: number; x: number; y: number; z: number; look: Place['look'] }[] = [
    { teeth: 36, x: 1.75, y: 0, z: 0, look: STEEL },
    { teeth: 24, x: 1.75, y: 0, z: 0, look: DARK },
    { teeth: 18, x: 1.75, y: 0, z: 0, look: BRIGHT },
    { teeth: 18, x: 1.75, y: 0, z: 0, look: STEEL },
  ]
  const reach = (a: number, b: number) => (a + b) * pitch
  const at: [number, number][] = [[0, 0]]
  const angles = [2.3, 0.35, 4.35]
  angles.forEach((a, i) => at.push([Math.cos(a) * reach(36, train[i + 1]!.teeth), Math.sin(a) * reach(36, train[i + 1]!.teeth)]))
  const cut = new Map<number, Mesh>()
  train.forEach((g, i) => {
    const mesh = cut.get(g.teeth) ?? gear(Math.max(6, g.teeth), g.teeth > 30 ? 0.3 : 0.44, g.teeth > 30 ? 0.16 : 0.24)
    cut.set(g.teeth, mesh)
    const r = g.teeth * pitch
    const speed = i === 0 ? 1.05 : (-1.05 * 36) / g.teeth
    // Phase that puts a tooth of the smaller one in the gap of the larger one, on the line between the centers.
    const line = i === 0 ? 0 : angles[i - 1]!
    const step = (2 * Math.PI) / g.teeth
    const phase = i === 0 ? 0 : line + Math.PI + ((line * 36) / g.teeth) + step * 0.5 + step * 0.45 * 2
    add(mesh, [
      { s: [1, r, r], p: [g.x, 0, 0], pivot: at[i]!, speed, phase, look: g.look },
      ...(i === 0 ? [] : [{ s: [1, r * 0.74, r * 0.74] as V3, p: [g.x + 0.62, 0, 0] as V3, pivot: at[i]!, speed, phase, look: DARK }]),
    ])
  })
  // Gear shafts and bearings.
  const pin = lathe([[-0.75, 0], [-0.75, 0.1], [0.95, 0.1], [0.95, 0]], seg(40))
  add(pin, at.slice(1).map((pivot, i) => ({ p: [1.75, 0, 0], pivot, speed: (-1.05 * 36) / train[i + 1]!.teeth, look: BRIGHT })))
  const plate = lathe([[-0.06, 0.12], [-0.06, 0.27], [-0.04, 0.3], [0.04, 0.3], [0.06, 0.27], [0.06, 0.12], [-0.06, 0.12]], seg(64))
  add(plate, at.flatMap((pivot) => [1.06, 2.78].map((x) => ({ p: [x, 0, 0] as V3, pivot, look: DARK }))))
  // Struts that join the bearings to the center.
  const link = lathe([[0, 0], [0, 0.055], [1, 0.055], [1, 0]], seg(24))
  const spoke = (a: number, len: number, x: number): number[] => {
    const [c, k] = [Math.cos(a), Math.sin(a)]
    // Takes the X axis of the part to the radial direction.
    return [0, 0, 1, x, c * len, -k, 0, c * 0.2, k * len, c, 0, k * 0.2, 0, 0, 0, 0, ...STEEL]
  }
  parts.push({ mesh: link, copies: angles.flatMap((a, i) => [1.06, 2.78].map((x) => spoke(a, reach(36, train[i + 1]!.teeth) - 0.42, x))) })

  // Rubber feet and support column.
  const foot = lathe([[0, 0], [0, 0.42], [0.12, 0.42], [0.2, 0.2], [0.72, 0.16], [0.72, 0]], seg(72))
  const stand = (x: number): number[] => [0, 1, 0, x, 1, 0, 0, FLOOR, 0, 0, 1, 0, 0, 0, 0, 0, ...RUBBER]
  parts.push({ mesh: foot, copies: [-2.35, 0.45, 2.78].map(stand) })
  return parts
}

export class Machine {
  /** Triangles sent per frame, adding shadow and reflection. */
  readonly triangles: number
  private readonly vaos: { vao: WebGLVertexArrayObject; count: number; copies: number }[] = []
  private readonly shadowMap: { fbo: WebGLFramebuffer; tex: WebGLTexture }
  private readonly main: { fbo: WebGLFramebuffer; samples: number; buffers: WebGLRenderbuffer[] }
  private readonly hdr: Target
  private readonly mirror: Target | null
  private readonly out: Target
  private readonly chain: Target[] = []

  private constructor(
    private readonly gl: GL,
    private readonly width: number,
    private readonly height: number,
    private readonly q: Preset,
    private readonly p: { body: Program; ground: Program; depth: Program; down: Program; up: Program; finish: Program; show: Program },
    parts: Part[],
  ) {
    let tris = 0
    for (const part of parts) {
      this.vaos.push(this.upload(part))
      tris += (part.mesh.index.length / 3) * part.copies.length
    }
    this.triangles = tris * (q.mirror ? 3 : 2)
    this.shadowMap = this.createShadow(q.shadow)
    this.hdr = createTarget(gl, width, height, gl.R11F_G11F_B10F)
    this.main = this.createMain()
    const m = q.mirror
    this.mirror = m ? createTarget(gl, Math.round(width * m), Math.round(height * m), gl.RGBA16F, { depth: true }) : null
    this.out = createTarget(gl, width, height, gl.RGBA8)
    if (q.bloom) for (let i = 1; i <= 6; i++) this.chain.push(createTarget(gl, Math.max(2, width >> i), Math.max(2, height >> i), gl.R11F_G11F_B10F))
  }

  static async create(gl: GL, width: number, height: number, quality: BenchQuality): Promise<Machine> {
    if (!gl.getExtension('EXT_color_buffer_float')) throw new SceneError(t('lab.noHdr'))
    const q = PRESETS[quality]
    const consts = `const int TAPS = ${q.shadowTaps};\nconst int LIGHTS = ${q.lights};\n`
    const [body, ground, depth, down, up, finish, show] = await Promise.all([
      createProgram(gl, VERTEX, consts + FRAGMENT),
      createProgram(gl, GROUND_VERTEX, consts + GROUND),
      createProgram(gl, DEPTH_VERTEX, 'void main(){}'),
      createProgram(gl, FULLSCREEN, DOWN),
      createProgram(gl, FULLSCREEN, UP),
      createProgram(gl, FULLSCREEN, FINISH),
      createProgram(gl, FULLSCREEN, SHOW),
    ])
    return new Machine(gl, width, height, q, { body, ground, depth, down, up, finish, show }, machineParts(q.detail, q.crowd))
  }

  private upload({ mesh, copies }: Part) {
    const { gl } = this
    const vao = gl.createVertexArray()
    gl.bindVertexArray(vao)
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer())
    gl.bufferData(gl.ARRAY_BUFFER, mesh.data, gl.STATIC_DRAW)
    for (const [i, o] of [[0, 0], [1, 12]] as const) {
      gl.enableVertexAttribArray(i)
      gl.vertexAttribPointer(i, 3, gl.FLOAT, false, 24, o)
    }
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer())
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(copies.flat()), gl.STATIC_DRAW)
    for (let i = 0; i < STRIDE / 4; i++) {
      gl.enableVertexAttribArray(2 + i)
      gl.vertexAttribPointer(2 + i, 4, gl.FLOAT, false, STRIDE * 4, i * 16)
      gl.vertexAttribDivisor(2 + i, 1)
    }
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, gl.createBuffer())
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, mesh.index, gl.STATIC_DRAW)
    gl.bindVertexArray(null)
    return { vao, count: mesh.index.length, copies: copies.length }
  }

  private createShadow(size: number) {
    const { gl } = this
    const tex = gl.createTexture()
    gl.bindTexture(gl.TEXTURE_2D, tex)
    gl.texStorage2D(gl.TEXTURE_2D, 1, gl.DEPTH_COMPONENT32F, size, size)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_COMPARE_MODE, gl.COMPARE_REF_TO_TEXTURE)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_COMPARE_FUNC, gl.LEQUAL)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
    const fbo = gl.createFramebuffer()
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo)
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.TEXTURE_2D, tex, 0)
    return { fbo, tex }
  }

  private createMain() {
    const { gl, width, height } = this
    const samples = Math.min(this.q.msaa, gl.getParameter(gl.MAX_SAMPLES) as number)
    const fbo = gl.createFramebuffer()
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo)
    const buffers = [
      [gl.R11F_G11F_B10F, gl.COLOR_ATTACHMENT0],
      [gl.DEPTH_COMPONENT24, gl.DEPTH_ATTACHMENT],
    ].map(([format, at]) => {
      const b = gl.createRenderbuffer()
      gl.bindRenderbuffer(gl.RENDERBUFFER, b)
      gl.renderbufferStorageMultisample(gl.RENDERBUFFER, samples, format!, width, height)
      gl.framebufferRenderbuffer(gl.FRAMEBUFFER, at!, gl.RENDERBUFFER, b)
      return b
    })
    if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE && !gl.isContextLost()) throw new SceneError(t('lab.noVram'))
    return { fbo, samples, buffers }
  }

  private parts() {
    const { gl } = this
    for (const v of this.vaos) {
      gl.bindVertexArray(v.vao)
      gl.drawElementsInstanced(gl.TRIANGLES, v.count, gl.UNSIGNED_INT, 0, v.copies)
    }
    gl.bindVertexArray(null)
  }

  private lights(t: number): Float32Array<ArrayBuffer> {
    const v = new Float32Array(24 * 4)
    for (let i = 0; i < this.q.lights; i++) {
      const a = i * 2.39996 + t * (0.25 + (i % 3) * 0.08) * (i % 2 ? 1 : -1)
      const r = 2.3 + (i % 4) * 0.45
      v.set([-3.4 + ((i * 1.37) % 7), Math.sin(a) * r * 0.8 + 0.7, Math.cos(a) * r, 5.5 / Math.sqrt(this.q.lights)], i * 4)
    }
    return v
  }

  private lit(p: Program, eye: V3, sun: V3, sunView: Mat, view: Mat, lights: Float32Array<ArrayBuffer>) {
    const { gl } = this
    p.use()
    gl.uniformMatrix4fv(p.u('uView'), false, view)
    gl.uniformMatrix4fv(p.u('uSunView'), false, sunView)
    gl.uniform3f(p.u('uEye'), ...eye)
    gl.uniform3f(p.u('uSun'), ...sun)
    gl.uniform1f(p.u('uFloor'), FLOOR)
    gl.uniform1f(p.u('uTexel'), 1 / this.q.shadow)
    gl.uniform4fv(p.u('uLights'), lights)
    bindTexture(gl, 0, this.shadowMap.tex, p.u('uShadow'))
  }

  /** Draws the frame of the instant `t`, in seconds. The same instant always produces the same image. */
  draw(t: number) {
    const { gl, p, q, width, height } = this
    const a = -0.62 + 0.62 * Math.sin(t * 0.21) + 0.12 * Math.sin(t * 0.47)
    const d = 7.1 - 1.15 * Math.sin(t * 0.17 + 0.6)
    const eye: V3 = [Math.sin(a) * d - 0.2, 0.95 + 0.85 * Math.sin(t * 0.19 + 0.8), Math.cos(a) * d]
    const view = multiply(perspective(0.72, width / height, 0.2, 60), lookAt(eye, [0.05 - 0.5 * Math.sin(a), -0.25, 0]))
    const sun = unit([-0.45, 1, 0.62])
    const sunView = multiply(ortho(4.6, 1, 22), lookAt([sun[0] * 11, sun[1] * 11, sun[2] * 11], [0, -0.3, 0]))
    const lights = this.lights(t)

    gl.enable(gl.DEPTH_TEST)
    gl.disable(gl.BLEND)
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.shadowMap.fbo)
    gl.viewport(0, 0, q.shadow, q.shadow)
    gl.clear(gl.DEPTH_BUFFER_BIT)
    gl.enable(gl.POLYGON_OFFSET_FILL)
    gl.polygonOffset(1.5, 2)
    p.depth.use()
    gl.uniformMatrix4fv(p.depth.u('uView'), false, sunView)
    gl.uniform1f(p.depth.u('uTime'), t)
    this.parts()
    gl.disable(gl.POLYGON_OFFSET_FILL)

    const bodies = (flip: number) => {
      this.lit(p.body, eye, sun, sunView, view, lights)
      gl.uniform1f(p.body.u('uTime'), t)
      gl.uniform1f(p.body.u('uFlip'), flip)
      this.parts()
    }
    if (this.mirror) {
      gl.bindFramebuffer(gl.FRAMEBUFFER, this.mirror.fbo)
      gl.viewport(0, 0, this.mirror.width, this.mirror.height)
      gl.clearColor(0, 0, 0, 0)
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT)
      bodies(-1)
    }
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.main.fbo)
    gl.viewport(0, 0, width, height)
    gl.clearColor(0.016, 0.018, 0.021, 1)
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT)
    bodies(1)
    this.lit(p.ground, eye, sun, sunView, view, lights)
    gl.uniform2f(p.ground.u('uRes'), width, height)
    gl.uniform1f(p.ground.u('uHasMirror'), this.mirror ? 1 : 0)
    bindTexture(gl, 1, (this.mirror ?? this.out).color, p.ground.u('uMirror'))
    gl.drawArrays(gl.TRIANGLES, 0, 3)

    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, this.main.fbo)
    gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, this.hdr.fbo)
    gl.blitFramebuffer(0, 0, width, height, 0, 0, width, height, gl.COLOR_BUFFER_BIT, gl.NEAREST)
    gl.invalidateFramebuffer(gl.READ_FRAMEBUFFER, [gl.COLOR_ATTACHMENT0, gl.DEPTH_ATTACHMENT])
    gl.disable(gl.DEPTH_TEST)
    this.post()
  }

  private post() {
    const { gl, p, chain, width, height } = this
    const pass = (to: Target) => {
      gl.bindFramebuffer(gl.FRAMEBUFFER, to.fbo)
      gl.viewport(0, 0, to.width, to.height)
      gl.drawArrays(gl.TRIANGLES, 0, 3)
    }
    p.down.use()
    chain.forEach((to, i) => {
      const from = chain[i - 1] ?? this.hdr
      gl.uniform2f(p.down.u('uTexel'), 1 / from.width, 1 / from.height)
      gl.uniform1f(p.down.u('uFirst'), i === 0 ? 1 : 0)
      bindTexture(gl, 0, from.color, p.down.u('uTex'))
      pass(to)
    })
    p.up.use()
    gl.enable(gl.BLEND)
    gl.blendFunc(gl.ONE, gl.ONE)
    for (let i = chain.length - 1; i > 0; i--) {
      const from = chain[i]!
      gl.uniform2f(p.up.u('uTexel'), 1 / from.width, 1 / from.height)
      bindTexture(gl, 0, from.color, p.up.u('uTex'))
      pass(chain[i - 1]!)
    }
    gl.disable(gl.BLEND)
    p.finish.use()
    gl.uniform2f(p.finish.u('uRes'), width, height)
    gl.uniform1f(p.finish.u('uBloomGain'), chain.length ? 0.22 : 0)
    bindTexture(gl, 0, this.hdr.color, p.finish.u('uTex'))
    bindTexture(gl, 1, (chain[0] ?? this.hdr).color, p.finish.u('uBloom'))
    pass(this.out)
  }

  /** Copies the last finished frame to the window. */
  show(w: number, h: number) {
    const { gl, p } = this
    gl.bindFramebuffer(gl.FRAMEBUFFER, null)
    gl.viewport(0, 0, w, h)
    p.show.use()
    gl.uniform2f(p.show.u('uRes'), w, h)
    bindTexture(gl, 0, this.out.color, p.show.u('uTex'))
    gl.drawArrays(gl.TRIANGLES, 0, 3)
  }
}
