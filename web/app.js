import { icon } from "./icons.js"
import { $, el, button, copy, api, notice, append, reset, updateStatus, closeFile } from "./render.js"

const saved = localStorage
const question = $("question")
const narrow = matchMedia("(max-width: 899px)")
const dark = matchMedia("(prefers-color-scheme: dark)")
const drafts = new Map(),
  unread = new Set()
let data,
  chatId = "",
  seq = 0,
  socket,
  delay = 500,
  busy = false,
  model = "",
  filter = saved.workspace || "",
  expanded = false
// Existing chats can belong to agents now hidden from the picker.
const names = { codex: "Codex", claude: "Claude Code", grok: "Grok Build", opencode: "OpenCode", mock: "Mock" }
const find = (list, id) => list.find((v) => v.id === id)
const chat = () => find(data.chats, chatId)
const workspace = () =>
  find(data.workspaces, chat()?.workspace_id || filter || $("target").value) || data.workspaces[0]
const agent = () => find(data.agents, $("agent").value)
const running = (c) => ["running", "queued"].includes(c?.status)
const settings = () => ({
  agent: $("agent").value,
  model,
  effort: $("variant").hidden ? $("effort").value : $("variant").value.trim(),
  allow_changes: $("changes").checked,
})
function upsert(list, item) {
  const i = list.findIndex((v) => v.id === item.id)
  if (i < 0) list.unshift(item)
  else list[i] = item
}
for (const n of document.querySelectorAll("[data-icon]")) {
  n.prepend(icon(n.dataset.icon))
  if (n.title) n.setAttribute("aria-label", n.title)
}
for (const b of document.querySelectorAll("[data-close]")) b.onclick = () => b.closest("dialog").close()
function theme() {
  const night = saved.theme ? saved.theme === "dark" : dark.matches
  document.documentElement.dataset.theme = night ? "dark" : "light"
  $("theme").replaceChildren(icon(night ? "sun" : "moon"))
}
theme()
dark.onchange = theme
$("theme").onclick = () => {
  saved.theme = document.documentElement.dataset.theme === "dark" ? "light" : "dark"
  theme()
}
$("author").value = saved.author || ""
$("author").oninput = (e) => (saved.author = e.target.value)
$("sidebarToggle").onclick = () =>
  document.body.classList.toggle(narrow.matches ? "drawer" : "collapsed")
$("shade").onclick = () => document.body.classList.remove("drawer")
$("closeFile").onclick = closeFile
document.addEventListener("keydown", (e) => {
  if (e.key !== "Escape" || document.querySelector("dialog[open],:popover-open")) return
  if (!$("file").hidden) closeFile()
  else document.body.classList.remove("drawer")
})
function popover(name, control, focus) {
  const menu = $(name)
  menu.addEventListener("toggle", (e) => {
    if (e.newState !== "open") return
    const r = $(control).getBoundingClientRect()
    menu.style.left = Math.max(8, Math.min(innerWidth - menu.offsetWidth - 8, r.left)) + "px"
    const above = r.top > innerHeight - r.bottom
    menu.style.maxHeight =
      Math.min(440, Math.max(120, (above ? r.top : innerHeight - r.bottom) - 16)) + "px"
    menu.style.bottom = above ? innerHeight - r.top + 6 + "px" : "auto"
    menu.style.top = above ? "auto" : r.bottom + 6 + "px"
    if (focus) $(focus).focus()
    else menu.querySelector("button:not([hidden])")?.focus()
  })
}
popover("workspaceMenu", "actions")
popover("starterMenu", "starters")
popover("modelMenu", "model", "search")
function confirmAction(title, text, label, action) {
  const d = $("confirm")
  $("confirmTitle").textContent = title
  $("confirmText").textContent = text
  $("yes").textContent = label
  d.returnValue = ""
  d.onclose = () => {
    if (d.returnValue === "yes") action()
  }
  d.showModal()
}
function age(time) {
  const s = Math.floor((Date.now() - time) / 1000)
  return s < 60
    ? "now"
    : s < 3600
      ? Math.floor(s / 60) + "m ago"
      : s < 86400
        ? Math.floor(s / 3600) + "h ago"
        : Math.floor(s / 86400) + "d ago"
}
function sidebar() {
  const nav = $("chats")
  const rows = data.chats
    .filter((c) => !filter || c.workspace_id === filter)
    .sort((a, b) => b.updated_at - a.updated_at)
  nav.replaceChildren()
  if (!rows.length) nav.append(el("p", "", "No chats yet. Ask the first question."))
  for (const c of rows) {
    const a = el("a", c.id === chatId ? "selected" : "")
    a.href = "/c/" + c.id
    a.title = c.title
    a.onclick = (e) => {
      if (e.button || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return
      e.preventDefault()
      go(c.id)
    }
    const dot = el("span", running(c) ? "dot pulse" : unread.has(c.id) ? "dot" : "")
    dot.title = running(c) ? c.status : unread.has(c.id) ? "New output" : ""
    a.append(
      dot,
      el("div", "", c.title),
      el("small", "", (names[c.agent] || c.agent) + " · " + age(c.updated_at)),
    )
    nav.append(a)
  }
}
function context() {
  const w = workspace()
  $("target").value = w?.id || ""
  $("summary").textContent =
    w?.repos.map((r) => (r.kind ? r.project : folderName(w, r))).join(", ") || ""
  $("actions").hidden = !w
  $("remove").hidden = w?.source === "config"
  $("pull").hidden = w?.source !== "cloned"
  $("actions").title = "Workspace actions" + (w ? " for " + w.name : "")
  badges()
}
$("target").onchange = () => {
  if (filter) {
    filter = saved.workspace = $("target").value
    $("workspace").value = filter
    sidebar()
  }
  context()
}
function folderName(w, r) {
  return (r.path === "." ? w.path : r.path).split("/").pop()
}
function badges() {
  const w = workspace(),
    row = $("badges")
  row.replaceChildren()
  if (!w || !chatId) return
  for (const r of w.repos.slice(0, expanded ? undefined : 3)) {
    const a = el(r.commit_url ? "a" : "span", "badge")
    a.title = [r.path, r.branch, r.date, r.head].join("\n")
    if (r.commit_url) {
      a.href = r.commit_url
      a.target = "_blank"
      a.rel = "noopener noreferrer"
    }
    a.append(
      icon(r.kind || "folder"),
      document.createTextNode(r.kind ? r.project : folderName(w, r)),
      el("code", "", r.short ? "@ " + r.short : "No commit"),
    )
    if (r.dirty) a.append(el("span", "modified", "modified"))
    if (r.may_be_local) a.append(el("span", "", "commit may be local"))
    row.append(a)
  }
  if (w.repos.length > 3)
    row.append(
      button(expanded ? "Less" : "+" + (w.repos.length - 3), () => {
        expanded = !expanded
        badges()
      }),
    )
}
function workspaces() {
  const previous = $("target").value
  if (!find(data.workspaces, filter)) filter = saved.workspace = ""
  const options = () => data.workspaces.map((w) => new Option(w.name, w.id))
  $("workspace").replaceChildren(new Option("All workspaces", ""), ...options())
  if (data.allow_add_workspaces) $("workspace").add(new Option("Add workspace...", "add"))
  $("workspace").value = filter
  $("target").replaceChildren(...options())
  if (find(data.workspaces, previous)) $("target").value = previous
  $("welcome").hidden = !!data.workspaces.length
  $("welcomeActions").hidden = !data.allow_add_workspaces
  $("locked").hidden = data.allow_add_workspaces
  $("home").hidden = !!chatId || !data.workspaces.length
  $("composer").hidden = !data.workspaces.length
  context()
  sidebar()
}
$("workspace").onchange = (e) => {
  if (e.target.value === "add") {
    e.target.value = filter
    add(false)
    return
  }
  filter = saved.workspace = e.target.value
  if (filter && chat()?.workspace_id !== filter) go("")
  workspaces()
}
let cloning, request
function tab(clone) {
  cloning = clone
  $("folderTab").classList.toggle("chosen", !clone)
  $("cloneTab").classList.toggle("chosen", clone)
  $("pathLabel").hidden = clone
  $("urlLabel").hidden = !clone
  $("path").required = !clone
  $("urls").required = clone
}
function add(clone) {
  tab(clone)
  $("progress").textContent = ""
  $("addDialog").showModal()
}
$("folderTab").onclick = () => tab(false)
$("cloneTab").onclick = () => tab(true)
$("folder").onclick = () => add(false)
$("clone").onclick = () => add(true)
$("addForm").onsubmit = async (e) => {
  e.preventDefault()
  request = String(Math.random()).slice(2)
  $("add").disabled = true
  $("progress").className = ""
  $("progress").textContent = cloning ? "Cloning repositories..." : "Reading repositories..."
  try {
    const w = await api("/api/workspaces", {
      name: $("name").value,
      request,
      ...(cloning
        ? {
            urls: $("urls")
              .value.split("\n")
              .map((s) => s.trim())
              .filter(Boolean),
          }
        : { path: $("path").value.trim() }),
    })
    upsert(data.workspaces, w)
    filter = saved.workspace = w.id
    $("addDialog").close()
    $("addForm").reset()
    go("")
  } catch (err) {
    $("progress").className = "error"
    $("progress").textContent = err.message
  } finally {
    $("add").disabled = false
  }
}
for (const action of ["remove", "refresh", "pull"])
  $(action).onclick = () => {
    $("workspaceMenu").hidePopover()
    const w = workspace(),
      base = "/api/workspaces/" + w.id
    const run = async () => {
      try {
        $("actions").disabled = true
        if (action === "remove") {
          await api(base, null, "DELETE")
          removeWorkspace(w.id)
        } else {
          const result = await api(base + "/" + action, {})
          upsert(data.workspaces, result)
          workspaces()
          notice("Updated " + result.name, $("actions"), false)
        }
      } catch (err) {
        notice(err.message, $("actions"))
      } finally {
        $("actions").disabled = false
      }
    }
    if (action === "remove")
      confirmAction(
        "Remove " + w.name + "?",
        "This deletes its chats. The folder and its files stay on the server.",
        "Remove",
        run,
      )
    else run()
  }
function removeWorkspace(id) {
  const open = chat()?.workspace_id === id
  data.workspaces = data.workspaces.filter((w) => w.id !== id)
  data.chats = data.chats.filter((c) => c.workspace_id !== id)
  if (open) go("", true)
  else workspaces()
}
function resize() {
  question.style.height = "auto"
  question.style.height = Math.max(54, Math.min(294, question.scrollHeight)) + "px"
}
question.oninput = resize
question.onkeydown = (e) => {
  if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
    e.preventDefault()
    if (!running(chat())) send()
  }
}
function fill(text) {
  $("starterMenu").hidePopover()
  const offset = question.value ? question.value.length + 2 : 0
  question.value = (offset ? question.value + "\n\n" : "") + text
  resize()
  question.focus()
  const m = text.match(/\[[^\]]+\]/)
  if (m) question.setSelectionRange(offset + m.index, offset + m.index + m[0].length)
}
function starters() {
  const symbols = ["map", "branch", "chart", "search", "store", "web", "shield", "read", "edit"]
  for (const id of ["cards", "starterMenu"]) {
    const container = $(id)
    container.replaceChildren()
    data.starters.forEach((s, i) => {
      const b = button("", () => fill(s.prompt))
      const title = el("strong", "", s.title)
      if (id === "cards") title.prepend(icon(symbols[i] || "chat"))
      b.append(title, el("span", "", s.description))
      b.title = s.description
      container.append(b)
    })
  }
}
function controls(s) {
  // Remembered settings can name an agent that this server no longer offers.
  // Then use the server defaults, not a mix of old and new values.
  if (!chatId && !find(data.agents, s.agent)?.installed && find(data.agents, data.defaults.agent)?.installed)
    s = { ...data.defaults, allow_changes: s.allow_changes }
  const picker = $("agent")
  picker.replaceChildren(
    ...data.agents.map((a) => {
      const opt = new Option(a.name + (a.installed ? "" : " (not installed on the server)"), a.id)
      opt.disabled = !a.installed
      return opt
    }),
  )
  if (chatId && !find(data.agents, s.agent)) picker.add(new Option((names[s.agent] || s.agent) + " (disabled)", s.agent))
  picker.value =
    chatId || find(data.agents, s.agent)?.installed
      ? s.agent
      : data.agents.find((a) => a.installed)?.id || ""
  picker.disabled = !!chatId
  picker.title = chatId
    ? "A chat keeps its agent. Start a new chat to use another one."
    : "Choose an agent"
  $("changes").checked = s.allow_changes
  chooseModel(picker.value === s.agent ? s.model : "", s.effort)
  if (!picker.value) picker.selectedIndex = 0
}
function chooseModel(id, effort) {
  const a = agent()
  model = id || a?.models[0]?.id || ""
  $("model").replaceChildren(el("span", "", model || "Select model"), icon("chevron"))
  $("model").title = model
  $("search").placeholder = "Search models"
  const m = find(a?.models || [], model)
  const levels = m?.efforts || a?.efforts || []
  const pick = $("effort")
  pick.hidden = !levels.length
  $("variant").hidden = a?.id !== "opencode"
  $("variant").value = a?.id === "opencode" ? effort || "" : ""
  pick.replaceChildren(...levels.map((l) => new Option(l, l)))
  pick.value = levels.includes(effort) ? effort : m?.default || levels[0] || ""
  $("search").value = ""
  modelList()
}
$("agent").onchange = () => chooseModel("", agent()?.id === "opencode" ? "" : data.defaults.effort)
function modelList() {
  const a = agent(),
    list = $("models")
  list.replaceChildren()
  if (a?.error) list.append(el("p", "error", a.error))
  for (const m of a?.models || []) {
    if (m.id.toLowerCase().includes($("search").value.trim().toLowerCase())) {
      list.append(
        button(
          m.id,
          () => {
            $("modelMenu").hidePopover()
            chooseModel(m.id, $("effort").value)
          },
          null,
          m.id === model ? "chosen" : "",
        ),
      )
    }
  }
  if (!list.children.length) list.append(el("p", "", "No matching models. Enter a model id."))
}
$("search").oninput = modelList
$("search").onkeydown = (e) => {
  if (e.key === "Enter") $("custom").click()
}
$("custom").onclick = () => {
  const text = $("search").value.trim()
  if (!text) {
    $("search").placeholder = "Enter a model id"
    $("search").focus()
    return
  }
  $("modelMenu").hidePopover()
  chooseModel(text, $("effort").value)
}
$("reload").onclick = async () => {
  $("reload").classList.add("spin")
  try {
    await api("/api/agents/refresh", {})
  } catch (e) {
    $("models").prepend(el("p", "error", e.message))
  } finally {
    setTimeout(() => $("reload").classList.remove("spin"), 1200)
  }
}
function status() {
  const c = chat(),
    run = running(c)
  $("send").replaceChildren(icon(run ? "stop" : "send"), document.createTextNode(run ? "Stop" : "Send"))
  $("send").disabled = busy
  $("send").classList.toggle("danger", run)
  $("title").textContent = c?.title || ""
  document.title = c ? c.title + " - repo-huddle" : "repo-huddle"
  $("delete").disabled = run
  updateStatus(c || {})
}
async function send(retry) {
  if (busy) return
  const text = retry || question.value
  const s = settings()
  let id = chatId
  if (running(chat())) {
    if (!retry) {
      try {
        await api("/api/chats/" + id + "/stop", { turn_id: chat().turn_id })
      } catch (e) {
        notice(e.message, $("send"))
      }
    } else notice("Wait for this turn to finish.", $("send"))
    return
  }
  if (!text.trim()) {
    notice("Enter a question.", question)
    question.focus()
    return
  }
  if (new Blob([text]).size > 102400) {
    notice("The question must fit in 100 KB.", question)
    return
  }
  if (!/^[a-zA-Z0-9_]{0,31}$/.test(s.effort)) {
    notice("Enter a valid model variant.", $("variant"))
    return
  }
  if (!agent()?.installed || !s.model) {
    notice("Choose an installed agent and a model.", $("agent"))
    return
  }
  busy = true
  status()
  try {
    if (!id) {
      const c = await api("/api/chats", {
        workspace_id: workspace().id,
        title: text.trim().split("\n")[0],
        ...s,
      })
      upsert(data.chats, c)
      id = c.id
      if (!chatId) {
        go(id)
        drafts.delete("")
        question.value = text
        resize()
      }
    }
    const c = await api("/api/chats/" + id + "/turns", { prompt: text, author: $("author").value, ...s })
    if (chatId !== id && drafts.get(id)?.text === text) drafts.delete(id)
    if (chatId === id) {
      if (!retry && question.value === text) {
        question.value = ""
        resize()
      }
      if (!running(chat()) && chat()?.turn_id !== c.turn_id) upsert(data.chats, c)
    }
    saved.settings = JSON.stringify(s)
  } catch (e) {
    notice(e.message, $("send"))
  } finally {
    busy = false
    status()
    sidebar()
  }
}
$("send").onclick = () => send()
$("title").onclick = () => {
  $("rename").value = chat().title
  $("title").hidden = true
  $("rename").hidden = false
  $("rename").select()
}
$("rename").onkeydown = (e) => {
  if (e.key === "Escape") {
    $("rename").value = chat().title
    $("rename").blur()
  }
  if (e.key === "Enter") $("rename").blur()
}
$("rename").onblur = async () => {
  $("rename").hidden = true
  $("title").hidden = false
  const title = $("rename").value.trim()
  if (!chat() || title === chat().title) return
  try {
    upsert(data.chats, await api("/api/chats/" + chatId, { title }, "PATCH"))
    sidebar()
    status()
  } catch (e) {
    notice(e.message, $("title"))
  }
}
$("share").onclick = () => copy(location.href, $("share"))
$("export").onclick = async () => {
  try {
    const text = await api("/api/chats/" + chatId + "/export", null, "GET", true)
    const a = el("a")
    a.download = "repo-huddle-" + chatId + ".md"
    a.href = URL.createObjectURL(new Blob([text], { type: "text/markdown" }))
    a.click()
    setTimeout(() => URL.revokeObjectURL(a.href), 1000)
  } catch (e) {
    notice(e.message, $("export"))
  }
}
function removeChat(id) {
  data.chats = data.chats.filter((c) => c.id !== id)
  drafts.delete(id)
  if (chatId === id) go("", true)
  else sidebar()
}
$("delete").onclick = () => {
  const id = chatId
  confirmAction(
    "Delete this chat?",
    "Everyone will lose access to this conversation.",
    "Delete",
    async () => {
      try {
        await api("/api/chats/" + id, null, "DELETE")
        removeChat(id)
      } catch (e) {
        notice(e.message, $("delete"))
      }
    },
  )
}
function subscribe() {
  if (socket?.readyState === 1) socket.send(JSON.stringify({ chat_id: chatId, seq }))
}
function go(id, replace = false) {
  if (id && !find(data.chats, id)) {
    notice("This chat is no longer available.")
    id = ""
    replace = true
  }
  if (!chatId || chat()) {
    if (question.value) drafts.set(chatId, { text: question.value, settings: settings() })
    else drafts.delete(chatId)
  }
  chatId = id
  seq = 0
  expanded = false
  unread.delete(id)
  if (chatId && filter && filter !== chat().workspace_id) filter = saved.workspace = chat().workspace_id
  const path = id ? "/c/" + id : "/"
  if (location.pathname !== path) history[replace ? "replaceState" : "pushState"]({}, "", path)
  document.body.classList.remove("drawer")
  $("home").hidden = !!id
  $("scroll").hidden = $("bar").hidden = !id
  $(id ? "bottom" : "homeBox").append($("composer"))
  reset(chat())
  workspaces()
  let initial
  try {
    initial = JSON.parse(saved.settings)
  } catch {}
  const draft = drafts.get(id)
  controls(draft?.settings || chat() || initial || data.defaults)
  question.value = draft?.text || ""
  resize()
  status()
  subscribe()
}
$("new").onclick = () => {
  go("")
  question.focus()
}
function route() {
  go(location.pathname.split("/")[2] || "", true)
}
window.onpopstate = route
function handle(msg) {
  switch (msg.type) {
    case "online":
      $("online").textContent = msg.count + " online"
      $("online").classList.add("live")
      break
    case "agents":
      {
        const previous = settings(),
          term = $("search").value
        data.agents = msg.agents
        controls(previous)
        if ($("modelMenu").matches(":popover-open")) {
          $("search").value = term
          modelList()
        }
      }
      break
    case "progress":
      if (request === msg.request) $("progress").textContent = msg.text
      break
    case "workspace":
      upsert(data.workspaces, msg.workspace)
      workspaces()
      break
    case "workspace_deleted":
      removeWorkspace(msg.id)
      break
    case "chat_deleted":
      removeChat(msg.id)
      break
    case "chat": {
      const c = msg.chat,
        old = find(data.chats, c.id)
      if (c.id !== chatId && c.seq > (old?.seq || 0)) unread.add(c.id)
      upsert(data.chats, c)
      sidebar()
      // Other tabs can start a turn. Only the local author chooses the
      // model and permissions for the next question in this composer.
      if (c.id === chatId) status()
      break
    }
    case "event":
      if (msg.chat_id !== chatId || msg.seq <= seq) break
      if (msg.seq !== seq + 1) {
        subscribe()
        break
      }
      seq = msg.seq
      append(msg, names, send)
      updateStatus(chat() || {})
      break
    case "caught_up":
      status()
      break
  }
}
function connect() {
  const ws = new WebSocket((location.protocol === "https:" ? "wss://" : "ws://") + location.host + "/ws")
  socket = ws
  let pending = []
  ws.onmessage = (e) => {
    const msg = JSON.parse(e.data)
    if (pending) pending.push(msg)
    else handle(msg)
  }
  ws.onopen = async () => {
    try {
      const next = await api("/api/bootstrap")
      if (ws !== socket || ws.readyState !== 1) return
      const first = !data
      if (data)
        for (const c of next.chats)
          if (c.id !== chatId && c.seq > (find(data.chats, c.id)?.seq || 0)) unread.add(c.id)
      data = next
      if (first) {
        starters()
        route()
      } else if (chatId && !chat()) go("", true)
      else {
        workspaces()
        controls(settings())
        status()
        subscribe()
      }
      for (const msg of pending) handle(msg)
      pending = null
      delay = 500
    } catch (e) {
      notice(e.message, $("online"))
      ws.close()
    }
  }
  ws.onclose = () => {
    $("online").textContent = "Reconnecting..."
    $("online").classList.remove("live")
    setTimeout(connect, delay)
    delay = Math.min(delay * 2, 12000)
  }
}
setInterval(() => {
  if (data && chat()) updateStatus(chat())
}, 1000)
setInterval(() => {
  if (data) sidebar()
}, 30000)
connect()
