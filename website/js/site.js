// ValkyrieOS website: taskbar, themes, pickers, the keyboard and the sky. No libraries, no tracking.
(() => {
  const root = document.documentElement, $ = (s, e = document) => e.querySelector(s), $$ = (s, e = document) => [...e.querySelectorAll(s)]
  const save = (k, v) => { try { localStorage.setItem(k, v) } catch {} }

  // ---- Taskbar: menu, quick settings, clock
  const pops = { start: $("#menu"), sliders: $("#quick") }
  const shut = focus => { for (const id in pops) { const b = $("#" + id); if (!pops[id].hidden) { pops[id].hidden = true; b.setAttribute("aria-expanded", "false"); if (focus) b.focus() } } }
  for (const id in pops) $("#" + id).addEventListener("click", () => {
    const open = pops[id].hidden; shut()
    pops[id].hidden = !open; $("#" + id).setAttribute("aria-expanded", open)
    if (open) $("a, input:checked", pops[id]).focus()
  })
  addEventListener("keydown", e => { if (e.key === "Escape") shut(true) })
  addEventListener("pointerdown", e => { if (!e.target.closest(".pop, .bar")) shut() })
  $("#menu").addEventListener("click", e => { if (e.target.closest("a")) shut() })
  const clock = $(".clock")
  const tick = () => { const n = new Date(); clock.innerHTML = n.toLocaleDateString([], { weekday: "short", month: "short", day: "numeric" }) + "<b>" + n.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" }) + "</b>" }
  tick(); setInterval(tick, 10000)

  // ---- Theme, accent, motion
  const themed = () => {
    const t = root.dataset.theme, a = root.dataset.accent
    $$("input[data-set=theme]").forEach(i => i.checked = i.value === t)
    $$("input[data-set=accent]").forEach(i => i.checked = i.value === a)
    const shot = $("#theme-shot"); if (shot) { shot.src = `img/t-${t}.webp`; shot.alt = `The Colors & Themes page of Settings in the ${t === "contrast" ? "High contrast" : t} theme` }
    sky && sky.look()
  }
  $$("input[data-set]").forEach(i => i.addEventListener("change", () => { root.dataset[i.dataset.set] = i.value; save("v-" + i.dataset.set, i.value); themed() }))
  const motion = $("#motion")
  motion.checked = root.classList.contains("motion")
  motion.addEventListener("change", () => { root.classList.toggle("motion", motion.checked); save("v-motion", motion.checked ? "on" : "off"); sky && sky.run() })

  // ---- Pickers (tabs)
  $$("[role=tablist]").forEach(list => {
    const tabs = $$("[role=tab]", list)
    const pick = (tab, focus) => {
      tabs.forEach(t => { const on = t === tab; t.setAttribute("aria-selected", on); t.tabIndex = on ? 0 : -1; $("#" + t.getAttribute("aria-controls")).hidden = !on })
      if (focus) { tab.focus(); tab.scrollIntoView({ block: "nearest", inline: "nearest" }) }
    }
    list.addEventListener("click", e => { const t = e.target.closest("[role=tab]"); if (t) pick(t) })
    list.addEventListener("keydown", e => {
      const i = tabs.indexOf(document.activeElement), n = tabs.length
      const to = { ArrowDown: i + 1, ArrowRight: i + 1, ArrowUp: i - 1, ArrowLeft: i - 1, Home: 0, End: n - 1 }[e.key]
      if (to !== undefined && i >= 0) { e.preventDefault(); pick(tabs[(to + n) % n], true) }
    })
    pick(tabs[0])
  })

  // ---- Where you are, in the taskbar
  const links = $$(".bar .links a[href^='#']"), spots = links.map(a => $(a.getAttribute("href"))).filter(Boolean)
  if (spots.length) {
    const mark = () => { let now = null; for (const s of spots) if (s.getBoundingClientRect().top < innerHeight * .45) now = s; links.forEach(a => a.classList.toggle("here", !!now && a.hash === "#" + now.id)) }
    addEventListener("scroll", mark, { passive: true }); mark()
  }

  // ---- Keyboard
  const board = $(".board")
  if (board) {
    const binds = JSON.parse($("#binds-data").textContent), out = $(".binds")
    const rows = ["Esc F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12 Print", "` 1 2 3 4 5 6 7 8 9 0 - = Backspace:2", "Tab:1.5 Q W E R T Y U I O P [ ] \\:1.5", "Caps:1.8 A S D F G H J K L ; ' Enter:2.2", "Shift:2.3 Z X C V B N M , . / Shift:1.7 Up", "Ctrl:1.4 Super:1.4 Alt:1.4 Space:5.6 Alt:1.2 Ctrl:1.2 Left Down Right"]
    const face = { Up: "↑", Down: "↓", Left: "←", Right: "→" }, held = new Set(["Shift", "Ctrl", "Super", "Alt"])
    const uses = k => binds.filter(b => b[0].split("+").pop() === k || (b[2] || []).includes(k))
    const esc = s => s.replace(/[<&]/g, c => ({ "<": "&lt;", "&": "&amp;" })[c])
    const combo = c => c.split("+").map(k => `<kbd>${face[k] || esc(k)}</kbd>`).join(" ")
    const show = key => {
      $$("button.key", board).forEach(b => b.setAttribute("aria-pressed", b.dataset.k === key))
      const list = uses(key), mods = new Set(list.flatMap(b => b[0].split("+").slice(0, -1)))
      $$(".key[data-mod]", board).forEach(k => k.classList.toggle("held", mods.has(k.dataset.mod)))
      out.innerHTML = list.map(b => `<div><span class="combo">${combo(b[0])}</span><span>${esc(b[1])}</span></div>`).join("")
    }
    board.innerHTML = rows.map(r => '<div class="row">' + r.split(" ").map(t => {
      const m = t.match(/^(.+?)(?::([\d.]+))?$/), k = m[1], w = m[2] ? ` style="--w:${m[2]}"` : "", f = face[k] || esc(k)
      return held.has(k) ? `<span class="key" data-mod="${k}"${w}>${f}</span>`
        : uses(k).length ? `<button class="key" type="button" data-k="${esc(k)}" aria-pressed="false" aria-label="${k} key"${w}>${f}</button>` : `<span class="key"${w} aria-hidden="true">${f}</span>`
    }).join("") + "</div>").join("")
    board.addEventListener("click", e => { const b = e.target.closest("button.key"); if (b) show(b.dataset.k) })
    board.addEventListener("keydown", e => { const k = e.key.length === 1 ? e.key.toUpperCase() : e.key.replace("Arrow", ""); if (!e.ctrlKey && !e.metaKey && !e.altKey && !["Enter", " ", "Tab"].includes(e.key) && uses(k).length) { e.preventDefault(); show(k); const b = $$("button.key", board).find(b => b.dataset.k === k); b && b.focus() } })
    show("W")
  }

  // ---- The sky: aurora, stars, far mountains and their reflection
  const FRAG = `precision highp float;
uniform vec2 r; uniform float t, h, day; uniform vec3 acc, bg; uniform vec2 m;
float hash(vec2 p){ return fract(sin(dot(p, vec2(41.3, 289.1))) * 43758.5453); }
float noise(vec2 p){ vec2 i = floor(p), f = fract(p); f = f*f*(3.-2.*f); return mix(mix(hash(i), hash(i+vec2(1,0)), f.x), mix(hash(i+vec2(0,1)), hash(i+vec2(1,1)), f.x), f.y); }
float fbm(vec2 p){ float a = .5, s = 0.; for (int i = 0; i < 4; i++) { s += a*noise(p); p = p*2.03 + 7.1; a *= .5; } return s; }
float ridge(float x, float seed){ float s = 0., a = .5, f = 1.; for (int i = 0; i < 6; i++) { s += a*(1. - abs(2.*noise(vec2(x*f + seed, seed)) - 1.)); f *= 2.1; a *= .48; } return s; }
vec3 sky(vec2 p){
  float y = p.y;
  vec3 c = mix(mix(vec3(.075,.17,.21), vec3(.018,.035,.06), smoothstep(0., .75, y)), mix(vec3(.93,.9,.88), vec3(.62,.73,.84), smoothstep(0., .8, y)), day);
  vec2 g = p*vec2(150.); vec2 id = floor(g); float s = hash(id);
  vec2 o = fract(g) - .5 - (vec2(hash(id+3.), hash(id+9.)) - .5)*.6;
  c += (1.-day)*step(.985, s)*smoothstep(.22, .0, length(o))*(.35+.65*hash(id+1.))*(.75+.25*sin(t*1.5+s*600.))*smoothstep(.05,.4,y);
  vec3 cool = mix(acc, vec3(.25,.9,.72), .55), warm = mix(acc, vec3(.55,.3,.85), .7), sum = vec3(0.);
  for (int i = 0; i < 4; i++) {
    float k = float(i);
    float x = p.x*(.85+.12*k) + k*3.7 + t*.012*(1.+k*.4);
    float base = .2 + .11*k + .2*(fbm(vec2(x*1.15, t*.03 + k*9.)) - .5) + .1*sin(x*1.4 + k*2.1) + (m.y-.5)*.02*k;
    float d = y - base;
    float ray = .42 + .58*noise(vec2(x*15. + fbm(vec2(x*3., t*.05))*5., t*.16 + k*5.));
    float glow = smoothstep(-.018, .012, d)*exp(-max(d, 0.)*(4.2+k*.6));
    float patchy = smoothstep(.32, .72, fbm(vec2(x*.9 - t*.02, k*4. + t*.015)) + .12*exp(-9.*pow(p.x - m.x, 2.)));
    sum += mix(cool, warm, smoothstep(.02, .42, d))*glow*ray*patchy*(.85 - .12*k);
  }
  return c + sum*mix(1.05, .28, day);
}
void main(){
  vec2 q = gl_FragCoord.xy/r; float asp = r.x/r.y;
  vec2 p = vec2(q.x*asp, (q.y - h)/(1. - h)*.95);
  bool water = h > 0. && q.y < h; float depth = 0.;
  if (water) { depth = (h - q.y)/h; p.y = depth*.62; p.x += (noise(vec2(q.x*asp*6., depth*depth*60. + 8./(depth+.12) + t*.5)) - .5)*.05*(.3+depth); p.y += (noise(vec2(q.x*asp*22., 26./(depth+.16) + t*.8)) - .5)*.07*(.25+depth); }
  vec3 c = sky(p);
  if (h > 0.) {
    float edge = abs(p.x/asp - .5)*2.;
    float a = pow(ridge(p.x*1.7, 3.2), 2.2)*1.05*(.3+.7*edge) - .02, b = pow(ridge(p.x*2.6, 8.6), 2.)*.5*(.2+.9*edge) - .03;
    float lit = noise(vec2(p.x*36., p.y*50.));
    vec3 far = mix(mix(vec3(.05,.1,.135), vec3(.2,.3,.35), smoothstep(.45,.75,lit)*smoothstep(.1,.28,p.y)), vec3(.63,.7,.78), day), near = mix(vec3(.025,.055,.075), vec3(.5,.58,.67), day);
    c = mix(c, far, smoothstep(.003, -.003, p.y - a)); c = mix(c, near, smoothstep(.003, -.003, p.y - b));
  }
  if (water) c = mix(c*mix(.72, .95, day), bg, smoothstep(.12, 1., depth));
  c += (hash(gl_FragCoord.xy) - .5)/255.*1.5;
  gl_FragColor = vec4(c, 1.);
}`
  const sky = (() => {
    const cv = $(".sky"), gl = cv && cv.getContext("webgl", { antialias: false, alpha: false, powerPreference: "low-power" })
    if (!gl) { cv && cv.remove(); return null }
    const mk = (type, src) => { const s = gl.createShader(type); gl.shaderSource(s, src); gl.compileShader(s); return s }
    const pr = gl.createProgram()
    gl.attachShader(pr, mk(gl.VERTEX_SHADER, "attribute vec2 a; void main(){ gl_Position = vec4(a, 0, 1); }")); gl.attachShader(pr, mk(gl.FRAGMENT_SHADER, FRAG)); gl.linkProgram(pr)
    if (!gl.getProgramParameter(pr, gl.LINK_STATUS)) { console.warn(gl.getProgramInfoLog(pr)); cv.remove(); return null }
    gl.useProgram(pr); gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer()); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW)
    gl.enableVertexAttribArray(0); gl.bindAttribLocation(pr, 0, "a"); gl.vertexAttribPointer(gl.getAttribLocation(pr, "a"), 2, gl.FLOAT, false, 0, 0)
    const u = n => gl.getUniformLocation(pr, n), U = { r: u("r"), t: u("t"), h: u("h"), day: u("day"), acc: u("acc"), bg: u("bg"), m: u("m") }
    const hero = cv.parentElement, small = hero.classList.contains("small")
    let seen = true, id = 0, last = 0, T = 40, mx = .7, my = .5, tx = .7, ty = .5
    const rgb = v => { const c = document.createElement("canvas").getContext("2d"); c.fillStyle = v; const n = parseInt(c.fillStyle.slice(1), 16); return [(n >> 16) / 255, (n >> 8 & 255) / 255, (n & 255) / 255] }
    const draw = () => { mx += (tx - mx) * .04; my += (ty - my) * .04; gl.uniform1f(U.t, T); gl.uniform2f(U.m, mx * cv.width / cv.height, my); gl.drawArrays(gl.TRIANGLES, 0, 3) }
    const size = () => { const s = Math.min(devicePixelRatio || 1, 1.25) * (innerWidth > 1700 ? .75 : 1); cv.width = Math.max(1, cv.clientWidth * s); cv.height = Math.max(1, cv.clientHeight * s); gl.viewport(0, 0, cv.width, cv.height); gl.uniform2f(U.r, cv.width, cv.height); gl.uniform1f(U.h, small ? 0 : 1 - parseFloat(getComputedStyle(hero).getPropertyValue("--horizon")) / 100); draw() }
    const look = () => { const s = getComputedStyle(root); gl.uniform3fv(U.acc, rgb(s.getPropertyValue("--accent").trim())); gl.uniform3fv(U.bg, rgb(s.getPropertyValue("--bg").trim())); gl.uniform1f(U.day, root.dataset.theme === "light" ? 1 : 0); draw() }
    const step = now => { id = 0; if (now - last > 30) { T += Math.min(.1, (now - last) / 1000); last = now; draw() } run() }
    const run = () => { if (!id && seen && !document.hidden && root.classList.contains("motion")) id = requestAnimationFrame(step) }
    new IntersectionObserver(e => { seen = e[0].isIntersecting; run() }).observe(cv)
    document.addEventListener("visibilitychange", run); addEventListener("resize", size)
    hero.addEventListener("pointermove", e => { tx = e.clientX / innerWidth; ty = 1 - e.clientY / innerHeight })
    return { look, run, start() { size(); look(); run() } }
  })()
  themed(); sky && sky.start()
})()
