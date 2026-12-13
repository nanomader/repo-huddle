import { marked } from "./vendor/marked.js"
import { icon } from "./icons.js"

export const $ = (id) => document.getElementById(id)
export function el(tag, cls = "", text = "") {
  const node = document.createElement(tag)
  if (cls) node.className = cls
  node.textContent = text
  return node
}
export function button(text, action, symbol, cls = "") {
  const node = el("button", cls, text)
  if (symbol) node.prepend(icon(symbol))
  node.onclick = () => action(node)
  return node
}
export async function api(url, body, method = body ? "POST" : "GET", raw = false) {
  const response = await fetch(url, {
    method,
    headers: body ? { "Content-Type": "application/json" } : {},
    body: body ? JSON.stringify(body) : undefined,
  })
  if (!response.ok) {
    const text = await response.text()
    let message
    try {
      message = JSON.parse(text).error
    } catch {
      message = text
    }
    throw Error(message || "The request failed. Try again.")
  }
  return raw ? response.text() : response.json()
}
let timeout
export function notice(message, control, error = true) {
  const box = $("notice")
  box.hidden = false
  box.classList.toggle("error", error)
  box.textContent = message
  const r = control?.getBoundingClientRect()
  box.style.left = Math.max(10, Math.min(innerWidth - box.offsetWidth - 12, r?.left ?? 24)) + "px"
  box.style.top =
    Math.max(
      10,
      Math.min(
        innerHeight - box.offsetHeight - 10,
        (r?.top ?? 90) > box.offsetHeight + 12
          ? (r?.top ?? 90) - box.offsetHeight - 8
          : (r?.bottom ?? 0) + 8,
      ),
    ) + "px"
  clearTimeout(timeout)
  timeout = setTimeout(() => (box.hidden = true), error ? 6500 : 2000)
}
export async function copy(text, node) {
  try {
    if (navigator.clipboard) await navigator.clipboard.writeText(text)
    else {
      const input = el("textarea")
      input.value = text
      document.body.append(input)
      input.select()
      const ok = document.execCommand("copy")
      input.remove()
      if (!ok) throw Error()
    }
    notice("Copied", node, false)
  } catch {
    notice("Could not copy. Check clipboard access.", node)
  }
}
function external(node, url) {
  node.href = url
  node.target = "_blank"
  node.rel = "noopener noreferrer"
}
function clock(ms) {
  const seconds = Math.floor(ms / 1000)
  return Math.floor(seconds / 60) + ":" + String(seconds % 60).padStart(2, "0")
}
function duration(ms) {
  if (ms == null) return ""
  if (ms < 1000) return ms + " ms"
  const seconds = Math.floor(ms / 1000)
  return (seconds >= 60 ? Math.floor(seconds / 60) + "m " : "") + (seconds % 60) + "s"
}
function stamp(t) {
  return new Date(t).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" })
}
function detail(title, cls) {
  const d = el("details", cls)
  d.append(el("summary", "", title))
  return d
}
function highlight(code, lang) {
  if (lang && code.length < 160000 && hljs.getLanguage(lang)) {
    return hljs.highlight(code, { language: lang, ignoreIllegals: true }).value
  }
  return null
}
function codeBlock(pre) {
  const code = pre.querySelector("code")
  if (!code) return
  const lang = code.className.match(/language-([\w+#.-]+)/)?.[1]
  const text = code.textContent
  if (!lang || /^(text|txt|plain|plaintext|ascii|diagram)$/i.test(lang) || !hljs.getLanguage(lang)) {
    pre.classList.add("diagram")
  } else {
    const html = highlight(text, lang)
    if (html) code.innerHTML = html
  }
  const wrap = el("div", "codeblock")
  pre.replaceWith(wrap)
  const b = button("Copy", (node) => copy(text, node), "copy")
  wrap.append(pre, b)
}
function imageLink(node, url, alt) {
  const img = el("img")
  img.alt = alt || "Image"
  img.onload = () => follow()
  const b = button("", () => view(url, img.alt), null, "image")
  b.title = "Expand image"
  b.append(img)
  node.replaceWith(b)
  img.onerror = () => b.replaceWith(el("span", "error", "Cannot open image. " + img.alt))
  img.src = url
}
function view(url, alt) {
  const dialog = $("viewer"),
    img = dialog.querySelector("img")
  img.src = url
  img.alt = alt
  let scale = 1,
    x = 0,
    y = 0,
    drag,
    move
  function update() {
    img.style.transform = "translate(" + x + "px," + y + "px) scale(" + scale + ")"
  }
  function zoom(next, e) {
    next = Math.max(1, Math.min(next, 12))
    const dx = e.clientX - innerWidth / 2,
      dy = e.clientY - innerHeight / 2
    x = next === 1 ? 0 : dx - ((dx - x) * next) / scale
    y = next === 1 ? 0 : dy - ((dy - y) * next) / scale
    scale = next
    update()
  }
  dialog.onkeydown = (e) => {
    const center = { clientX: innerWidth / 2, clientY: innerHeight / 2 }
    switch (e.key) {
      case "+":
      case "=":
        zoom(scale * 1.25, center)
        break
      case "-":
        zoom(scale / 1.25, center)
        break
      case "0":
        zoom(1, center)
        break
      case "ArrowUp":
        y += 40
        break
      case "ArrowDown":
        y -= 40
        break
      case "ArrowLeft":
        x += 40
        break
      case "ArrowRight":
        x -= 40
        break
      default:
        return
    }
    e.preventDefault()
    update()
  }
  img.onwheel = (e) => {
    e.preventDefault()
    zoom(scale * (e.deltaY > 0 ? 0.85 : 1.18), e)
  }
  img.onpointerdown = (e) => {
    e.preventDefault()
    img.setPointerCapture(e.pointerId)
    drag = [e.clientX - x, e.clientY - y]
    move = false
  }
  img.onpointermove = (e) => {
    if (!drag) return
    move ||= Math.abs(e.clientX - drag[0] - x) + Math.abs(e.clientY - drag[1] - y) > 2
    if (move) {
      x = e.clientX - drag[0]
      y = e.clientY - drag[1]
      update()
    }
  }
  img.onpointerup = (e) => {
    drag = null
    if (!move) zoom(scale === 1 ? 2 : 1, e)
  }
  img.onpointercancel = () => (drag = null)
  update()
  dialog.showModal()
}

export function closeFile() {
  $("file").hidden = true
  $("source").replaceChildren()
  fileObserver?.disconnect()
  $("source").onscroll = null
  fileRequest++
}
let fileRequest = 0
async function openFile(base, ref) {
  fileObserver?.disconnect()
  $("source").onscroll = null
  const request = ++fileRequest
  const url = base + "/file?path=" + encodeURIComponent(ref.path)
  $("file").hidden = false
  $("filepath").textContent = ref.path
  $("checkout").textContent = ref.repo
    ? [
        "Current file",
        ref.repo.project || ref.repo.path,
        ref.repo.short ? "Turn started at " + ref.repo.short : "No commit",
        ref.repo.dirty ? "modified at start" : "",
        ref.repo.may_be_local ? "commit may be local" : "",
      ]
        .filter(Boolean)
        .join(" · ")
    : "Current file"
  $("openSite").hidden = !ref.url
  if (ref.url) {
    $("openSite").textContent = "Open on " + (ref.repo.kind === "github" ? "GitHub" : "GitLab")
    external($("openSite"), ref.url)
  }
  $("copyFile").onclick = () => copy(ref.url || new URL(url, location.href).href, $("copyFile"))
  const source = $("source")
  source.textContent = "Opening file..."
  $("closeFile").focus()
  try {
    const text = await api(url, null, "GET", true)
    if (request !== fileRequest) return
    const ext = ref.path.split(".").pop().toLowerCase()
    const lines = text.split("\n"),
      height = 21
    const canvas = el("div", "lines")
    canvas.style.height = lines.length * height + "px"
    source.replaceChildren(canvas)
    source.scrollTop = Math.max(0, ((ref.start || 1) - 5) * height)
    // Only keep the visible window and a few extra lines in the DOM.
    const cache = new Map()
    let first = -1,
      last = -1
    function paint() {
      const from = Math.max(0, Math.floor(source.scrollTop / height) - 20)
      const to = Math.min(lines.length, from + Math.ceil(source.clientHeight / height) + 40)
      if (first === from && last === to) return
      first = from
      last = to
      const rows = document.createDocumentFragment()
      for (let i = from; i < to; i++) {
        const row = el("div", i + 1 >= ref.start && i + 1 <= ref.end ? "cited" : "")
        const code = el("code", "", lines[i])
        if (!cache.has(i)) cache.set(i, lines[i].length < 5000 ? highlight(lines[i], ext) : null)
        if (cache.get(i)) code.innerHTML = cache.get(i)
        row.append(el("span", "num", i + 1), code)
        rows.append(row)
      }
      canvas.style.paddingTop = from * height + "px"
      canvas.replaceChildren(rows)
    }
    source.onscroll = paint
    source.scrollLeft = 0
    paint()
    fileObserver?.disconnect()
    fileObserver = new ResizeObserver(paint)
    fileObserver.observe(source)
  } catch (e) {
    if (request === fileRequest) source.textContent = e.message
  }
}
let fileObserver
const isURL = (s) => /^[a-z][a-z\d+.\-]*:|^\/\//i.test(s) && !/^.+:\d+(?:-\d+|:\d+)?$/.test(s)
function render(block, turn, chat, inline = false) {
  const node = block.node,
    images = [],
    links = []
  const renderer = new marked.Renderer()
  // Suppress raw HTML and never give the browser a remote image source.
  renderer.html = () => ""
  renderer.link = (token) =>
    '<a data-link="' +
    (links.push(token.href) - 1) +
    '">' +
    renderer.parser.parseInline(token.tokens) +
    "</a>"
  renderer.image = (token) => '<span data-image="' + (images.push(token) - 1) + '"></span>'
  const html = inline ? marked.parseInline(block.text, { renderer }) : marked.parse(block.text, { renderer })
  const safe = DOMPurify.sanitize(html, {
    RETURN_DOM_FRAGMENT: true,
    ALLOWED_TAGS: [
      "p",
      "a",
      "span",
      "strong",
      "em",
      "blockquote",
      "ul",
      "ol",
      "li",
      "code",
      "pre",
      "del",
      "h1",
      "h2",
      "h3",
      "h4",
      "h5",
      "h6",
      "table",
      "thead",
      "tbody",
      "th",
      "td",
      "tr",
      "hr",
      "br",
    ],
    ALLOWED_ATTR: ["href", "title", "class", "start", "data-image", "data-link"],
  })
  node.replaceChildren(safe)
  node.querySelectorAll("pre").forEach(codeBlock)
  for (const table of node.querySelectorAll("table")) {
    const container = el("div", "table-scroll")
    container.tabIndex = 0
    table.replaceWith(container)
    container.append(table)
  }
  const candidates = new Map()
  function candidate(n, s, img) {
    if (!s || s.length > 4096) return
    if (!candidates.has(s)) candidates.set(s, [])
    candidates.get(s).push([n, img])
  }
  for (const a of node.querySelectorAll("a")) {
    const href = links[a.dataset.link] || ""
    if (/^(https?:\/\/|mailto:|\/\/)/i.test(href)) external(a, href)
    else {
      a.removeAttribute("href")
      if (!isURL(href)) {
        let path = href
        try {
          path = decodeURIComponent(href)
        } catch {}
        candidate(a, path)
      }
    }
  }
  for (const code of node.querySelectorAll("code")) {
    if (!code.closest("pre,a")) candidate(code, code.textContent)
  }
  for (const n of node.querySelectorAll("span[data-image]")) {
    const img = images[n.dataset.image]
    if (!img) continue
    const s = img.href
    if (/^data:image\/(?:png|jpeg|gif|webp|svg\+xml)[;,]/i.test(s)) imageLink(n, s, img.text)
    else if (/^(?:https?:)?\/\//i.test(s)) {
      const a = el("a", "", img.text || s)
      external(a, s)
      n.replaceWith(a)
    } else if (!isURL(s)) {
      n.textContent = img.text || s
      let path = s
      try {
        path = decodeURIComponent(s)
      } catch {}
      candidate(n, path, img)
    } else n.textContent = img.text || "Unsupported image"
  }
  if (!candidates.size) return
  clearTimeout(block.resolve)
  block.resolve = setTimeout(
    async () => {
      if (!node.isConnected) return
      const base = "/api/workspaces/" + chat.workspace_id
      const names = [...candidates.keys()]
      const missing = names.filter((s) => !turn.refs.has(s))
      try {
        if (missing.length) {
          const refs = await api(base + "/resolve", { candidates: missing, turn_id: turn.id })
          missing.forEach((s, i) => {
            turn.refs.set(s, refs[i])
          })
        }
        for (const s of names) {
          const ref = turn.refs.get(s)
          if (!ref?.found) continue
          for (const [n, img] of candidates.get(s)) {
            if (!n.isConnected) continue
            if (img) {
              imageLink(n, base + "/raw?path=" + encodeURIComponent(ref.path), img.text)
              continue
            }
            const lines = ref.start ? ":" + ref.start + (ref.end > ref.start ? "-" + ref.end : "") : ""
            const a = el("a", "reference", ref.path + lines)
            external(a, ref.url || base + "/file?path=" + encodeURIComponent(ref.path))
            if (ref.repo?.head) a.title = "Turn started at " + ref.repo.head
            a.onclick = (e) => {
              if (e.ctrlKey || e.metaKey || e.shiftKey || e.altKey || e.button) return
              e.preventDefault()
              openFile(base, ref)
            }
            n.replaceWith(a)
          }
        }
        follow()
      } catch (e) {
        if (node.isConnected) notice(e.message, node)
      }
    },
    turn.done ? 0 : 120,
  )
}

let current,
  active,
  followBottom = true,
  lastPosition = 0
const scroll = $("scroll")
export function follow() {
  if (followBottom) {
    scroll.scrollTop = scroll.scrollHeight
    lastPosition = scroll.scrollTop
  }
  $("jump").hidden = followBottom || !current
}
scroll.onscroll = () => {
  if (scroll.scrollHeight - scroll.scrollTop - scroll.clientHeight < 32) followBottom = true
  else if (scroll.scrollTop < lastPosition) followBottom = false
  lastPosition = scroll.scrollTop
  $("jump").hidden = followBottom
}
$("jump").onclick = () => {
  followBottom = true
  follow()
}
new ResizeObserver(follow).observe($("turns"))
export function reset(chat) {
  current = chat
  active = null
  followBottom = true
  $("turns").replaceChildren()
  closeFile()
  follow()
}
export function updateStatus(chat) {
  if (!active || active.done || chat.turn_id !== active.id || chat.id !== current?.id) return
  const working = chat.status === "running"
  active.status.classList.toggle("running", working)
  if (working) active.status.textContent = "Working " + clock(Math.max(0, Date.now() - chat.started_at))
}
function start(event, names) {
  const p = event.payload
  const article = el("article")
  const ask = el("div", "ask")
  const prompt = el("div", "prompt", p.prompt)
  const more = button("Show all", (b) => {
    prompt.classList.remove("cut")
    b.remove()
    follow()
  })
  prompt.classList.add("cut")
  ask.append(el("div", "who", p.author + ", " + stamp(event.created_at)), prompt, more)
  const header = el("div", "row response")
  const status = el("span", "status", "Queued")
  const settings = [p.model, p.effort].filter(Boolean).join(" / ")
  const permission = typeof p.allow_changes === "boolean" ? (p.allow_changes ? "Changes allowed" : "Read only") : ""
  header.append(
    el("strong", "", names[p.agent] || p.agent),
    el("span", "", [settings, permission].filter(Boolean).join(" · ")),
    status,
  )
  article.append(ask, header)
  $("turns").append(article)
  requestAnimationFrame(() => {
    more.hidden = prompt.scrollHeight <= prompt.clientHeight + 1
  })
  active = {
    article,
    id: event.turn_id,
    status,
    blocks: [],
    steps: new Map(),
    refs: new Map(),
    prompt: p.prompt,
    base: "/api/chats/" + event.chat_id,
  }
}
function delta(turn, event) {
  const p = event.payload
  const thinking = event.kind === "thinking_delta"
  let block = turn.last
  if (!block || block.id !== p.block) {
    const node = el(thinking ? "pre" : "div", thinking ? "" : "markdown")
    block = { id: p.block, text: "", node, thinking }
    turn.blocks.push(block)
    turn.last = block
    if (thinking) {
      const d = detail("Thinking", "thinking")
      d.append(node)
      turn.article.append(d)
    } else turn.article.append(node)
  }
  block.text += p.text
  if (block.pending) return
  const chat = current
  const wait = Math.max(0, 60 - (performance.now() - (block.time || 0)))
  block.pending = setTimeout(() => {
    block.pending = null
    block.time = performance.now()
    if (!block.node.isConnected) return
    if (thinking) block.node.textContent = block.text
    else {
      try {
        render(block, turn, chat)
      } catch {
        block.node.textContent = block.text
      }
    }
    follow()
  }, wait)
}
// Codex prints the shell invocation as a display string. Leave nested
// quoting, pipes and redirects in the command itself untouched.
function commandText(command) {
  const match = command.match(
    /^(?:\S*\/)?(?:bash|zsh|sh|dash|ksh|fish)\s+(?:(?:-l|--login|--noprofile|--norc)\s+)*-(?:lc|cl|c)\s+([\s\S]+)$/,
  )
  if (!match) return command
  const body = match[1]
  const quote = body[0]
  return (quote === '"' || quote === "'") && body.endsWith(quote) ? body.slice(1, -1) : body
}
function stepText({ kind, input, title }) {
  if (kind === "command") {
    const raw = typeof input === "string" ? input : input?.command
    const command = typeof raw === "string" ? raw : title
    return [commandText(command), "$ " + command]
  }
  if (typeof input === "string") return [title, input]
  if (["read", "edit", "search"].includes(kind)) {
    const files = Array.isArray(input) ? input : [input]
    const path = files
      .map((f) => f?.file_path || f?.filePath || f?.path || f?.target_file)
      .filter(Boolean)
      .join(", ")
    const pattern = input?.pattern || input?.query || input?.search_term
    const location = [pattern, path].filter(Boolean).join(" in ")
    if (location) {
      const action = { read: "Read", edit: "Edit", search: "Search" }[kind]
      return [action + " " + location, location]
    }
  }
  return [title, JSON.stringify(input, null, 2)]
}
function tokens(n) {
  if (n < 1000) return String(n)
  return Number((n / 1000).toFixed(n >= 100000 ? 0 : 1)) + "k"
}
function step(turn, event) {
  const p = event.payload
  if (!turn.group) {
    turn.group = detail("", "steps")
    turn.article.append(turn.group)
  }
  const d = detail("", "step")
  const status = el("span", "stepStatus", "Working")
  const [title, input] = stepText(p)
  d.firstChild.append(icon(p.kind), el("span", "command", title), status)
  const data = el("pre", "", input)
  d.append(data)
  turn.group.append(d)
  const n = turn.group.children.length - 1
  const count = n + (n === 1 ? " step" : " steps")
  turn.group.firstChild.replaceChildren(el("strong", "", count), el("span", "latest", title))
  turn.steps.set(p.tool_id, { status, data, start: event.created_at })
}
function finish(turn, p, retry) {
  turn.done = true
  turn.article.classList.add("finished")
  turn.status.className = "status " + p.status
  const time = duration(p.duration_ms)
  turn.status.textContent = {
    done: "Done in " + time,
    failed: "Failed",
    stopped: "Stopped",
    interrupted: "Interrupted (the server restarted)",
  }[p.status]
  for (const s of turn.steps.values()) if (!s.done) s.status.textContent = "No result"
  if (p.error || p.stderr) {
    const box = el("div", "failure", p.error || "The agent failed.")
    if (p.stderr) {
      const log = detail("Error output", "")
      log.append(el("pre", "", p.stderr))
      box.append(log)
    }
    turn.article.append(box)
  }
  const footer = el("footer", "row")
  const u = p.usage || {},
    input = u.input_tokens ?? u.input,
    output = u.output_tokens ?? u.output
  const counts = [
    input != null ? tokens(input) + " in" : "",
    output != null ? tokens(output) + " out" : "",
  ].filter(Boolean).join(", ")
  footer.append(el("span", "", [time, counts].filter(Boolean).join(" · ")))
  footer.append(
    button(
      "Copy answer",
      (b) =>
        copy(
          turn.blocks
            .filter((v) => !v.thinking)
            .map((v) => v.text)
            .join("\n\n"),
          b,
        ),
      "copy",
    ),
  )
  footer.append(
    button("Show full prompt", async (b) => {
      try {
        const data = await api(turn.base + "/prompt/" + turn.id)
        $("full").querySelector("pre").textContent = data.prompt
        $("full").showModal()
      } catch (e) {
        notice(e.message, b)
      }
    }),
  )
  if (p.status !== "done") footer.append(button("Try again", () => retry(turn.prompt), "refresh"))
  turn.article.append(footer)
}
export function append(event, names, retry) {
  const { kind, payload: p } = event
  if (kind === "turn_started") {
    start(event, names)
    follow()
    return
  }
  const turn = active
  if (!turn || turn.id !== event.turn_id) return
  if (!kind.endsWith("_delta")) turn.last = null
  if (!kind.startsWith("tool_")) turn.group = null
  if (kind.endsWith("_delta")) delta(turn, event)
  if (kind === "tool_started") step(turn, event)
  if (kind === "tool_finished") {
    const s = turn.steps.get(p.tool_id)
    if (s) {
      s.done = true
      s.status.textContent =
        (p.status === "ok" ? "Done" : "Error") +
        " · " +
        duration(p.duration_ms ?? event.created_at - s.start)
      s.status.classList.toggle("error", p.status !== "ok")
      s.data.textContent += "\n\n" + p.output
    }
  }
  if (kind === "note") {
    const node = el("p", "note")
    turn.article.append(node)
    try {
      render({ node, text: p.text }, turn, current, true)
    } catch {
      node.textContent = p.text
    }
  }
  if (kind === "turn_finished") finish(turn, p, retry)
  follow()
}
