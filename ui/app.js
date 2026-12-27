const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (s) => document.querySelector(s);
const el = (tag, cls) => { const e = document.createElement(tag); if (cls) e.className = cls; return e; };

let state = { convo: null, streaming: false, curText: null, curRaw: "", typingEl: null,
              reasoningEl: null, reasoningRaw: "", attachments: [], stick: true, folder: "", cfg: {}, toolCards: {} };

const MODEL_LABELS = { "deepseek-flash": "DeepSeek V4.1 Flash", "deepseek-v4-pro": "DeepSeek V4 Pro" };
const MODEL_DESC = { "deepseek-flash": "Cepat & hemat biaya", "deepseek-v4-pro": "Paling pintar & mendalam" };

// Custom, rounded model dropdown (native <select> popups can't be styled in WebView2).
function closeModelMenu(){ const m = document.getElementById("model-menu"); if (m) m.classList.add("hidden"); }
function buildModelPicker(){
  const cur = document.getElementById("model-cur"), menu = document.getElementById("model-menu");
  if (!cur || !menu) return;
  cur.textContent = MODEL_LABELS[state.cfg.model] || state.cfg.model || "Model";
  menu.innerHTML = "";
  (state.cfg.models || []).forEach(m => {
    const act = m === state.cfg.model;
    const opt = el("div", "model-opt" + (act ? " active" : ""));
    opt.innerHTML = `<div class="mo-name">${esc(MODEL_LABELS[m] || m)}${act ? '<i class="fa-solid fa-check"></i>' : ''}</div><div class="mo-desc">${esc(MODEL_DESC[m] || "")}</div>`;
    opt.onclick = () => { invoke("set_model", { model: m }).then(refreshConfig); closeModelMenu(); };
    menu.appendChild(opt);
  });
}

// Generic rounded dropdown: wraps a native <select>, keeps it as the source of
// truth (change events still fire) but renders a styled, radius-consistent menu.
function closeAllDropdowns(){ document.querySelectorAll(".cs-menu,.model-menu").forEach(m => m.classList.add("hidden")); }
function enhanceSelect(sel, opts){
  opts = opts || {};
  if (!sel || sel.dataset.enhanced) return;
  sel.dataset.enhanced = "1";
  const wrap = el("div", "cs" + (opts.cls ? " " + opts.cls : ""));
  sel.parentNode.insertBefore(wrap, sel);
  const btn = el("button", "cs-btn"); btn.type = "button";
  const label = el("span", "cs-label");
  btn.appendChild(label);
  btn.insertAdjacentHTML("beforeend", '<i class="fa-solid fa-chevron-down cs-chev"></i>');
  const menu = el("div", "cs-menu hidden" + (opts.up ? " up" : ""));
  wrap.appendChild(btn); wrap.appendChild(menu); wrap.appendChild(sel); // select kept inside, hidden
  function render(){
    const o = sel.options[sel.selectedIndex];
    label.textContent = o ? o.text : "";
    menu.innerHTML = "";
    Array.from(sel.options).forEach((op, i) => {
      const act = i === sel.selectedIndex;
      const it = el("div", "cs-opt" + (act ? " active" : "") + (op.disabled ? " disabled" : ""));
      it.innerHTML = `<span>${esc(op.text)}</span>${act ? '<i class="fa-solid fa-check"></i>' : ""}`;
      if (!op.disabled) it.onclick = () => { sel.value = op.value; sel.dispatchEvent(new Event("change", { bubbles: true })); render(); closeAllDropdowns(); };
      menu.appendChild(it);
    });
  }
  btn.onclick = (e) => { e.stopPropagation(); const open = !menu.classList.contains("hidden"); closeAllDropdowns(); if (!open) menu.classList.remove("hidden"); };
  sel.addEventListener("change", render);
  sel._csRender = render;
  render();
}

const I18N = {
  id: { new_chat:"Obrolan baru", skills:"Skills", memory:"Memory", instructions:"Instruksi", settings:"Pengaturan",
        history:"Riwayat", hint:"Enter untuk kirim · Shift+Enter baris baru", general:"Umum", theme:"Theme",
        save:"Simpan", edit_skill:"Edit Skill", delete:"Hapus" },
  en: { new_chat:"New chat", skills:"Skills", memory:"Memory", instructions:"Instructions", settings:"Settings",
        history:"History", hint:"Enter to send · Shift+Enter for newline", general:"General", theme:"Theme",
        save:"Save", edit_skill:"Edit Skill", delete:"Delete" },
};
function applyI18n(lang) {
  const d = I18N[lang] || I18N.id;
  document.querySelectorAll("[data-i18n]").forEach(e => { const k = e.getAttribute("data-i18n"); if (d[k]) e.textContent = d[k]; });
}

/* ---------- markdown (lightweight) ---------- */
function esc(s){ return s.replace(/[&<>]/g, c => ({ "&":"&amp;","<":"&lt;",">":"&gt;" }[c])); }
function md(raw){
  const parts = raw.split("```");
  let out = "";
  for (let i=0;i<parts.length;i++){
    if (i % 2 === 1){
      let seg = parts[i];
      const nl = seg.indexOf("\n");
      if (nl > -1){ const first = seg.slice(0,nl).trim(); if (first && !first.includes(" ") && first.length < 16) seg = seg.slice(nl+1); }
      out += `<pre><code>${esc(seg.replace(/\n$/,""))}</code></pre>`;
    } else {
      let t = esc(parts[i]);
      t = t.replace(/`([^`]+)`/g,"<code>$1</code>").replace(/\*\*([^*]+)\*\*/g,"<strong>$1</strong>");
      t = t.split(/\n{2,}/).map(p => p.trim() ? `<p>${p.replace(/\n/g,"<br>")}</p>` : "").join("");
      out += t;
    }
  }
  return out;
}

/* ---------- chat rendering ---------- */
const chat = () => $("#chat");
// Auto-scroll only when the user is already near the bottom — don't yank them
// down while they're reading scrolled-up content.
const nearBottom = () => { const s = $("#scroll"); return s.scrollHeight - s.scrollTop - s.clientHeight < 90; };
const scrollDown = () => { if (state.stick){ const s = $("#scroll"); s.scrollTop = s.scrollHeight; } };

function clearChat(){ chat().innerHTML = ""; }
function showEmpty(){
  clearChat();
  const e = el("div","empty");
  e.innerHTML = `<h1>DERAGO<span class="ai">AI</span></h1><div>Mau bahas apa hari ini?</div>`;
  chat().appendChild(e);
}
function addMessage(role, content, id){
  const m = el("div","msg "+role);
  if (id != null) m.dataset.id = id;
  const r = el("div","role");
  r.innerHTML = role === "user" ? "Anda" : `<i class="fa-solid fa-robot dot"></i> DERAGO AI`;
  m.appendChild(r);
  let body;
  if (role === "user"){ body = el("div","bubble"); body.textContent = content; m.appendChild(body); }
  else { body = el("div","body"); body.innerHTML = md(content || ""); m.appendChild(body); enhanceCode(body); }
  m.appendChild(buildActions(role, id, body));
  chat().appendChild(m);
  scrollDown();
  return body;
}

// Hover toolbar: copy / regenerate (assistant) · edit / delete (user).
function buildActions(role, id, body){
  const bar = el("div","msg-actions");
  const mk = (icon, title, fn) => { const b = el("button","act"); b.title = title; b.innerHTML = `<i class="fa-solid ${icon}"></i>`; b.onclick = fn; return b; };
  bar.appendChild(mk("fa-copy","Salin", (e) => copyText(body.innerText, e)));
  if (role === "assistant"){
    bar.appendChild(mk("fa-arrows-rotate","Buat ulang jawaban terakhir", () => regenerate()));
  } else if (id != null){
    bar.appendChild(mk("fa-pen","Edit & kirim ulang", () => startEdit(id, body)));
    bar.appendChild(mk("fa-trash","Hapus dari sini", () => removeMessage(id)));
  }
  return bar;
}

// Add a copy button to each code block.
function enhanceCode(body){
  body.querySelectorAll("pre").forEach(pre => {
    if (pre.querySelector(".code-copy")) return;
    const b = el("button","code-copy"); b.innerHTML = `<i class="fa-solid fa-copy"></i>`;
    b.title = "Salin kode"; b.onclick = (e) => copyText(pre.innerText, e);
    pre.appendChild(b);
  });
}

async function copyText(t, e){
  try { await navigator.clipboard.writeText(t); }
  catch { const ta = el("textarea"); ta.value = t; document.body.appendChild(ta); ta.select(); try { document.execCommand("copy"); } catch {} ta.remove(); }
  if (e && e.clientX != null) cursorToast("Disalin", e.clientX, e.clientY);
}
// Tiny bubble that pops at the cursor and fades — no fixed UI space taken.
function cursorToast(text, x, y){
  const t = el("div","cursor-toast"); t.textContent = text;
  document.body.appendChild(t);
  t.style.left = x + "px"; t.style.top = y + "px";
  requestAnimationFrame(() => t.classList.add("show"));
  setTimeout(() => { t.classList.remove("show"); setTimeout(() => t.remove(), 180); }, 800);
}
function flash(msg){ const s = $("#status"); s.textContent = msg; setTimeout(() => { if (s.textContent === msg) s.textContent = ""; }, 1500); }

function regenerate(){
  if (state.streaming || state.convo == null) return;
  const asst = chat().querySelectorAll(".msg.assistant");
  if (asst.length) asst[asst.length - 1].remove();
  chat().querySelectorAll(".tool").forEach(c => c.remove());
  state.streaming = true; setSendMode(true); $("#status").textContent = "";
  resetStream(); showTyping();
  invoke("rerun", { convoId: state.convo });
}

function removeMessage(id){
  if (state.streaming) return;
  invoke("delete_message", { id }).then(() => openConvo(state.convo));
}

function startEdit(id, body){
  if (state.streaming) return;
  const msg = body.closest(".msg");
  const ta = el("textarea","edit-area"); ta.value = body.textContent;
  const bar = el("div","edit-bar");
  const save = el("button","btn primary"); save.textContent = "Simpan & kirim ulang";
  const cancel = el("button","btn ghost"); cancel.textContent = "Batal";
  bar.append(save, cancel);
  body.replaceWith(ta); msg.appendChild(bar);
  ta.focus(); ta.style.height = ta.scrollHeight + "px";
  cancel.onclick = () => openConvo(state.convo);
  save.onclick = () => {
    const text = ta.value.trim(); if (!text) return;
    const nb = el("div","bubble"); nb.textContent = text;
    ta.replaceWith(nb); bar.remove();
    let n = msg.nextSibling; while (n){ const nx = n.nextSibling; n.remove(); n = nx; }
    state.streaming = true; setSendMode(true); $("#status").textContent = "";
    resetStream(); showTyping();
    invoke("edit_message", { id, text });
  };
}

function stripMarkers(s){ return s.replace(/\[\[remember:[\s\S]*?\]\]/gi, ""); }

// A thinking caret shown before the first token / tool of a turn.
function showTyping(){
  removeTyping();
  const body = addMessage("assistant", "");
  body.innerHTML = `<span class="typing"><span></span><span></span><span></span></span>`;
  state.typingEl = body.closest(".msg");
}
function removeTyping(){ if (state.typingEl){ state.typingEl.remove(); state.typingEl = null; } }

// Append streamed text into the current assistant block, creating one when
// needed. A tool card closes the current block so the follow-up text opens a
// NEW block *below* the card — this is what fixes "need to restart to see reply".
function ensureTextBlock(){
  removeTyping();
  if (!state.curText){
    if (state.reasoningEl) state.reasoningEl.open = false; // collapse thinking when answer begins
    state.curText = addMessage("assistant", ""); state.curRaw = "";
  }
  return state.curText;
}

// deepseek-reasoner: live "thinking" shown in a collapsible block above the answer.
function ensureReasoningBlock(){
  removeTyping();
  if (!state.reasoningEl){
    const d = el("details","think"); d.open = true;
    d.innerHTML = `<summary><i class="fa-solid fa-lightbulb"></i> Proses berpikir</summary><div class="think-body"></div>`;
    chat().appendChild(d);
    state.reasoningEl = d; state.reasoningRaw = "";
  }
  return state.reasoningEl;
}
function renderReasoning(){
  if (!state.reasoningEl) return;
  state.reasoningEl.querySelector(".think-body").textContent = state.reasoningRaw;
  scrollDown();
}
function renderCur(withCaret){
  if (!state.curText) return;
  state.curText.innerHTML = md(stripMarkers(state.curRaw)) + (withCaret ? `<span class="caret"></span>` : "");
  scrollDown();
}
function closeTextBlock(){ if (state.curText){ renderCur(false); enhanceCode(state.curText); state.curText = null; } }
function resetStream(){ state.curText = null; state.curRaw = ""; state.reasoningEl = null; state.reasoningRaw = ""; state.toolCards = {}; removeTyping(); }

/* ---------- tool cards (inline approval) ---------- */
function addToolCard(p){
  removeTyping();
  closeTextBlock();                 // finish any text so the card sits below it
  const needs = p.needs !== false;  // read-only / auto tools arrive with needs:false
  const card = el("div","tool");
  const actions = needs
    ? `<div class="actions">
         <button class="btn primary" data-act="approve">Setujui &amp; jalankan</button>
         <button class="btn ghost" data-act="always">Selalu izinkan (sesi ini)</button>
         <button class="btn ghost" data-act="deny">Tolak</button>
       </div>`
    : `<div class="actions"><span class="desc">menjalankan otomatis…</span></div>`;
  card.innerHTML = `<div class="head"><span class="kind">${esc(p.kind)}</span></div>
    <div class="summary">${esc(p.summary)}</div>
    ${p.detail ? `<div class="desc">${esc(p.detail)}</div>` : ""}
    ${actions}`;
  chat().appendChild(card);
  state.toolCards[p.id] = card;
  if (needs){
    card.querySelector('[data-act="approve"]').onclick = () => decide(p.id, true, card);
    card.querySelector('[data-act="deny"]').onclick = () => decide(p.id, false, card);
    card.querySelector('[data-act="always"]').onclick = () => { invoke("allow_session"); decide(p.id, true, card); };
  }
  scrollDown();
}
function decide(id, ok, card){
  invoke(ok ? "approve_tool" : "deny_tool", { id });
  const a = card.querySelector(".actions");
  if (a) a.innerHTML = ok ? `<span class="desc">menjalankan…</span>` : `<span class="pill no">ditolak</span>`;
}
function toolResult(p){
  // find the most recent card without a result
  const cards = Object.values(state.toolCards);
  const card = cards.reverse().find(c => !c.dataset.done);
  if (!card) return;
  card.dataset.done = "1";
  const a = card.querySelector(".actions"); if (a) a.remove();
  const pill = el("span", "pill " + (p.approved ? "ok" : "no"));
  pill.textContent = p.approved ? "selesai" : "ditolak";
  card.querySelector(".head").appendChild(pill);
  if (p.preview){ const r = el("div","result"); r.textContent = p.preview; card.appendChild(r); }
  scrollDown();
}

/* ---------- send / stop ---------- */
async function doSend(){
  const ta = $("#input");
  const text = ta.value.trim();
  if (!text) return;
  if (state.streaming){ $("#status").textContent = "Tunggu jawaban selesai dulu…"; return; }
  if (!state.cfg.has_key){ showOnboarding(); return; }
  if (chat().querySelector(".empty")) clearChat();
  state.stick = true;
  const userBody = addMessage("user", text);
  ta.value = ""; ta.style.height = ""; document.querySelector(".composer").classList.remove("expanded");
  const atts = state.attachments.slice();
  state.streaming = true; setSendMode(true);
  $("#status").textContent = "";
  resetStream(); showTyping();
  const res = await invoke("send", { convoId: state.convo, text, attachments: atts, folder: state.folder || null });
  state.attachments = []; renderAttachments();
  const isNew = state.convo === null;
  state.convo = res.convo_id;
  // Give the just-sent user message its id + edit/delete actions (no reload).
  const m = userBody && userBody.closest(".msg");
  if (m){ m.dataset.id = res.user_msg_id; const bar = m.querySelector(".msg-actions"); if (bar) bar.replaceWith(buildActions("user", res.user_msg_id, userBody)); }
  if (isNew) loadConvos();
}
function stop(){ invoke("stop"); }
function setSendMode(streaming){
  const b = $("#send");
  b.classList.toggle("stop", streaming);
  b.innerHTML = streaming ? `<i class="fa-solid fa-stop"></i>` : `<i class="fa-solid fa-paper-plane"></i>`;
  b.onclick = streaming ? stop : doSend;
}

/* ---------- data loads ---------- */
function folderName(f){ return f ? f.split(/[\\/]/).filter(Boolean).pop() : ""; }

async function loadConvos(){
  const list = await invoke("list_convos");
  const h = $("#history"); h.innerHTML = "";
  for (const c of list){
    const row = el("div","conv" + (c.id === state.convo ? " active" : "") + (c.pinned ? " pinned" : ""));
    if (c.id === state.convo) $("#topbar-title").textContent = c.title || "";

    const main = el("div","conv-main");
    const trow = el("div","title-row");
    if (c.pinned){ const pin = el("i","pin-ind fa-solid fa-thumbtack"); trow.appendChild(pin); }
    const t = el("div","title"); t.textContent = c.title; trow.appendChild(t);
    main.appendChild(trow);
    const sub = el("div","conv-sub");
    const fn = folderName(c.folder);
    sub.innerHTML = fn
      ? `<i class="fa-solid fa-folder"></i> ${esc(fn)}`
      : `<i class="fa-regular fa-folder"></i> Tanpa folder`;
    if (!fn) sub.classList.add("none");
    main.appendChild(sub);
    main.onclick = () => openConvo(c.id);
    row.appendChild(main);

    const acts = el("div","conv-acts");
    const pinBtn = el("button","cact"); pinBtn.title = c.pinned ? "Lepas pin" : "Sematkan (pin)";
    pinBtn.innerHTML = `<i class="fa-solid fa-thumbtack"></i>`;
    pinBtn.onclick = (e) => { e.stopPropagation(); invoke("set_pinned", { convoId: c.id, pinned: !c.pinned }).then(loadConvos); };
    const renBtn = el("button","cact"); renBtn.title = "Ganti nama";
    renBtn.innerHTML = `<i class="fa-solid fa-pen"></i>`;
    renBtn.onclick = (e) => { e.stopPropagation(); startRename(row, c); };
    const delBtn = el("button","cact danger"); delBtn.title = "Hapus";
    delBtn.innerHTML = `<i class="fa-solid fa-trash"></i>`;
    delBtn.onclick = (e) => { e.stopPropagation(); invoke("delete_convo", { id: c.id }).then(() => { if (state.convo===c.id){ state.convo=null; state.folder=""; setFolderLabel(); $("#topbar-title").textContent=""; showEmpty(); } loadConvos(); }); };
    acts.appendChild(pinBtn); acts.appendChild(renBtn); acts.appendChild(delBtn);
    row.appendChild(acts);

    h.appendChild(row);
  }
}
function startRename(row, c){
  const trow = row.querySelector(".title-row");
  const inp = el("input","rename-input"); inp.value = c.title;
  trow.replaceWith(inp); inp.focus(); inp.select();
  const commit = async (save) => {
    if (save){ const v = inp.value.trim(); if (v && v !== c.title) await invoke("rename_convo", { convoId: c.id, title: v }); }
    loadConvos();
  };
  inp.addEventListener("keydown", (e) => {
    if (e.key === "Enter"){ e.preventDefault(); commit(true); }
    else if (e.key === "Escape"){ e.preventDefault(); commit(false); }
  });
  inp.addEventListener("blur", () => commit(true));
}
async function openConvo(id){
  if (state.streaming) return;
  showChat();
  state.convo = id;
  state.folder = await invoke("get_folder", { convoId: id }); setFolderLabel();
  const msgs = await invoke("open_convo", { id });
  clearChat(); state.stick = true;
  let shown = 0;
  for (const m of msgs){ if (m.role === "context") continue; addMessage(m.role, m.content, m.id); shown++; }
  if (!shown) showEmpty();
  scrollDown();
  loadConvos();
}
function newChat(){ if (state.streaming) return; showChat(); state.convo = null; state.folder = ""; setFolderLabel(); $("#topbar-title").textContent = ""; showEmpty(); loadConvos(); $("#input").focus(); }

/* ---------- custom window controls ---------- */
(function windowControls(){
  try {
    const w = window.__TAURI__.window.getCurrentWindow();
    $("#win-min").onclick = () => w.minimize();
    $("#win-max").onclick = () => w.toggleMaximize();
    $("#win-close").onclick = () => w.close();
  } catch(e){ /* not in Tauri */ }
})();

/* ---------- onboarding (first run) ---------- */
function showOnboarding(){
  const o = $("#onboarding"); o.classList.remove("hidden");
  o.querySelector('[data-step="1"]').hidden = false;
  o.querySelector('[data-step="2"]').hidden = true;
  $("#onb-err").textContent = "";
}
function onbStep(n){
  const o = $("#onboarding");
  o.querySelector('[data-step="1"]').hidden = (n !== 1);
  o.querySelector('[data-step="2"]').hidden = (n !== 2);
  if (n === 2) setTimeout(() => $("#onb-key").focus(), 60);
}
$("#pv-deepseek").onclick = () => onbStep(2);
$("#onb-back").onclick = () => onbStep(1);
async function onbStart(){
  const name = $("#onb-name").value.trim();
  const key = $("#onb-key").value.trim();
  if (!key){ $("#onb-err").textContent = "Isi API key dulu."; return; }
  const btn = $("#onb-start"); btn.disabled = true; $("#onb-err").textContent = "";
  if (name) await invoke("set_profile", { profile: name });
  await invoke("set_key", { key });
  await refreshConfig();
  $("#onboarding").classList.add("hidden");
  btn.disabled = false;
  $("#input").focus();
}
$("#onb-start").onclick = onbStart;
function fillProfile(){
  const p = (state.cfg.profile || "").trim();
  $("#pname").textContent = p || "Profil";
  $("#avatar").textContent = (p ? p[0] : "?").toUpperCase();
}
// DeepSeek account balance, shown next to the profile name.
async function loadBalance(){
  const b = $("#pbalance");
  if (!state.cfg.has_key){ b.textContent = ""; return; }
  try { const v = await invoke("get_balance"); b.textContent = v ? ("Saldo " + v) : ""; }
  catch { b.textContent = ""; }
}
$("#onb-key").addEventListener("keydown", (e) => { if (e.key === "Enter"){ e.preventDefault(); onbStart(); } });

/* ---------- project folder ---------- */
function setFolderLabel(){
  const name = state.folder ? state.folder.split(/[\\/]/).filter(Boolean).pop() : "Workspace";
  const chip = $("#folder-chip");
  $("#folder-name").textContent = name;
  const t = state.folder ? ("Buka folder: " + state.folder) : "Pilih folder workspace untuk obrolan ini";
  chip.title = t;
  chip.classList.toggle("set", !!state.folder);
  $("#folder-clear").classList.toggle("hidden", !state.folder);
  const ws = $("#ws-btn"); if (ws) ws.title = t;
}
async function pickFolder(){
  try {
    const sel = await invoke("plugin:dialog|open", { options: { directory: true, multiple: false } });
    if (!sel) return;
    state.folder = Array.isArray(sel) ? sel[0] : sel;
    setFolderLabel();
    if (state.convo != null) await invoke("set_convo_folder", { convoId: state.convo, folder: state.folder });
    flash("Folder diset: " + state.folder);
  } catch(e){ flash("Gagal pilih folder: " + e); }
}
// Folder chosen → open it in Explorer; not chosen → open the folder picker.
function folderAction(){
  if (state.folder) invoke("open_path", { path: state.folder });
  else pickFolder();
}
// Clear the chosen folder → back to "Workspace".
async function clearFolder(e){
  if (e) e.stopPropagation();
  state.folder = null;
  setFolderLabel();
  if (state.convo != null){ try { await invoke("set_convo_folder", { convoId: state.convo, folder: "" }); } catch(_){} }
  flash("Kembali ke Workspace");
}
$("#folder-chip").onclick = folderAction;
$("#folder-clear").onclick = clearFolder;

/* ---------- in-place pages (Skills / Memory) ---------- */
function showView(name){
  if (state.streaming && name) { /* allow viewing while streaming */ }
  document.querySelectorAll(".page").forEach(p => p.classList.add("hidden"));
  const main = document.querySelector(".main");
  if (!name){ main.classList.remove("viewing"); return; }
  main.classList.add("viewing");
  const p = $("#page-"+name); if (p) p.classList.remove("hidden");
  if (name === "skills") loadSkills();
  if (name === "memory") loadMemory();
  if (name === "vworkspace") loadVw();
  if (name === "settings") fillSettings();
}
function showChat(){ showView(null); }
document.querySelectorAll("[data-view]").forEach(b => b.onclick = () => showView(b.getAttribute("data-view")));
document.querySelectorAll("[data-back]").forEach(b => b.onclick = () => showChat());
document.addEventListener("keydown", (e) => { if (e.key === "Escape" && document.querySelector(".main.viewing") && !document.querySelector(".overlay:not(.hidden)")) showChat(); });

/* settings (popup) */
function fillSettings(){
  const c = state.cfg;
  $("#set-name").value = c.profile || "";
  $("#set-theme").value = c.theme || "dark";
  $("#set-lang").value = c.language || "id";
  ["#set-theme","#set-lang"].forEach(s => { const e = $(s); if (e && e._csRender) e._csRender(); });
  $("#set-voice").checked = !!c.voice;
  $("#set-tools").checked = !!c.tools_enabled;
  $("#set-auto").checked = !!c.auto_tools;
  $("#set-vw").checked = !!c.virtual_workspace;
  const t = (c.temperature == null) ? 1.0 : c.temperature;
  $("#set-temp").value = t; $("#temp-val").textContent = Number(t).toFixed(1);
  $("#set-maxtok").value = c.max_tokens == null ? 4096 : c.max_tokens;
  $("#set-key").value = "";
  $("#set-key").placeholder = c.has_key ? "•••••••• (tersimpan)" : "sk-…";
  $("#set-agent2-key").value = "";
  $("#set-agent2-key").placeholder = c.has_agent2 ? "•••••••• (tersimpan)" : "Tempel API key agent ke-2…";
  applyVwGate();
  const box = $("#set-models"); box.innerHTML = ""; box.dataset.model = c.model || "";
  // Informational only — the active model is highlighted; switching is done in the composer.
  (c.models || []).forEach(m => {
    const card = el("div", "model-row" + (m === c.model ? " active" : ""));
    card.innerHTML = `<i class="fa-solid fa-microchip"></i><span class="mr-name">${esc(MODEL_LABELS[m] || m)}</span><span class="mr-desc">${esc(MODEL_DESC[m] || "")}</span>${m === c.model ? '<span class="mr-badge">Aktif</span>' : ""}`;
    box.appendChild(card);
  });
  setDirty(false); // Save appears only after a change
}
// Virtual Workspace stays locked until the 2nd-agent API key is saved.
function applyVwGate(){
  const unlocked = !!(state.cfg && state.cfg.has_agent2);
  const vw = $("#set-vw"); if (vw){ vw.disabled = !unlocked; if (!unlocked) vw.checked = false; }
  const row = $("#vw-row"); if (row) row.classList.toggle("locked", !unlocked);
  const lock = $("#vw-lock"); if (lock) lock.classList.toggle("hidden", unlocked);
}
// Save button shows only when a General/Model field changes (Tools apply instantly).
function setDirty(on){ $("#set-foot").classList.toggle("dirty", on); }
function markDirty(){ setDirty(true); }
function openSettings(){ fillSettings(); showOverlay("ov-settings"); }
$("#profile-btn").onclick = openSettings;
$("#settings-btn").onclick = openSettings;
document.querySelectorAll("[data-set-close]").forEach(b => b.onclick = () => hideOverlay("ov-settings"));
["#set-name","#set-theme","#set-lang","#set-voice","#set-temp","#set-maxtok","#set-key","#set-agent2-key"].forEach(sel => {
  const e = $(sel); if (e){ e.addEventListener("input", markDirty); e.addEventListener("change", markDirty); }
});
$("#set-temp").addEventListener("input", () => { $("#temp-val").textContent = Number($("#set-temp").value).toFixed(1); });

// Tools tab: apply instantly with a confirmation (no Save button).
function toolToggle(sel, cmd, argName, label){
  const inp = $(sel); if (!inp) return;
  inp.addEventListener("change", () => {
    const want = inp.checked;
    askConfirm(
      want ? ("Aktifkan " + label + "?") : ("Matikan " + label + "?"),
      want ? ("Fitur \"" + label + "\" akan diaktifkan.") : ("Fitur \"" + label + "\" akan dimatikan."),
      async () => { await invoke(cmd, { [argName]: want }); await refreshConfig(); },
      () => { inp.checked = !want; },           // cancel → revert
      want ? "Aktifkan" : "Matikan"
    );
  });
}
toolToggle("#set-tools", "set_tools", "enabled", "Tools");
toolToggle("#set-auto", "set_auto_tools", "auto", "Mode otomatis");
toolToggle("#set-vw", "set_virtual_workspace", "enabled", "Virtual Workspace");

document.querySelectorAll(".seg").forEach(s => s.onclick = () => {
  document.querySelectorAll(".seg").forEach(x => x.classList.remove("active"));
  s.classList.add("active");
  const pane = s.getAttribute("data-seg");
  document.querySelectorAll("[data-pane]").forEach(p => p.hidden = p.getAttribute("data-pane") !== pane);
});

// Virtual Workspace tabs (Dashboard / Target / Goals / Result) — UI preview only.
document.querySelectorAll(".vw-tab").forEach(t => t.onclick = () => {
  const pane = t.getAttribute("data-vpane");
  document.querySelectorAll(".vw-tab").forEach(x => x.classList.toggle("active", x === t));
  document.querySelectorAll(".vw-pane").forEach(p => p.classList.toggle("hidden", p.getAttribute("data-vpane") !== pane));
});
// Floating workspace assistant — morph FAB <-> chat box
let vwChatAnim = null;
function setVwChat(open){
  const chat = $("#vw-chat"), fab = $("#vw-fab");
  clearTimeout(vwChatAnim);
  if (open){
    chat.classList.remove("hidden", "closing");
    fab.classList.add("open");
  } else {
    fab.classList.remove("open");
    chat.classList.add("closing");
    vwChatAnim = setTimeout(() => { chat.classList.add("hidden"); chat.classList.remove("closing"); }, 200);
  }
}
$("#vw-fab").onclick = () => setVwChat($("#vw-chat").classList.contains("hidden"));
$("#vw-chat-x").onclick = () => setVwChat(false);

/* ---------- Virtual Workspace files (agent2.md + goals/targets .md) ---------- */
let vwFormKind = null;
function openVwForm(kind, title, label){
  vwFormKind = kind;
  $("#vwf-title").textContent = title;
  $("#vwf-label").textContent = label;
  $("#vwf-name").value = "";
  $("#vwf-content").value = "";
  $("#vwf-content-field").classList.toggle("hidden", kind !== "goals"); // Goals: nama + isi .md
  showOverlay("ov-vwform");
  setTimeout(() => $("#vwf-name").focus(), 30);
}
document.querySelectorAll("[data-vwf-close]").forEach(b => b.onclick = () => hideOverlay("ov-vwform"));
$("#vwf-save").onclick = async () => {
  const name = $("#vwf-name").value.trim();
  if (!name){ $("#vwf-name").focus(); return; }
  try {
    if (vwFormKind === "task") await invoke("vw_task_add", { name });
    else await invoke("vw_create", { kind: vwFormKind, name, body: $("#vwf-content").value });
    hideOverlay("ov-vwform");
    await loadVw();
    flash((vwFormKind === "task" ? "Target" : "Goal") + " ditambahkan.");
  } catch(e){ flash("Gagal: " + e); }
};
$("#vwf-name").addEventListener("keydown", e => { if (e.key === "Enter"){ e.preventDefault(); $("#vwf-save").click(); } });

let vwEditKind = null, vwEditId = null;
async function openVwEdit(kind, id, title){
  vwEditKind = kind; vwEditId = id;
  $("#vwe-title").textContent = title;
  $("#vwe-delete").classList.toggle("hidden", kind === "agent2");
  let content = "";
  try { content = (kind === "agent2") ? await invoke("get_agent2_md") : await invoke("vw_get", { kind, id }); } catch(e){ content = ""; }
  $("#vwe-body").value = content;
  showOverlay("ov-vwedit");
  setTimeout(() => $("#vwe-body").focus(), 30);
}
document.querySelectorAll("[data-vwe-close]").forEach(b => b.onclick = () => hideOverlay("ov-vwedit"));
$("#vwe-save").onclick = async () => {
  const content = $("#vwe-body").value;
  try {
    if (vwEditKind === "agent2") await invoke("save_agent2_md", { content });
    else await invoke("vw_save", { kind: vwEditKind, id: vwEditId, content });
    hideOverlay("ov-vwedit");
    await loadVw();
    flash("Tersimpan.");
  } catch(e){ flash("Gagal simpan: " + e); }
};
$("#vwe-delete").onclick = () => {
  if (vwEditKind === "agent2") return;
  askConfirm("Hapus berkas ini?", "Berkas .md akan dihapus permanen.", async () => {
    await invoke("vw_delete", { kind: vwEditKind, id: vwEditId });
    hideOverlay("ov-vwedit");
    await loadVw();
    flash("Dihapus.");
  }, null, "Hapus");
};
/* ---------- Update (source dari GitHub, repo tertanam) ---------- */
const GH_REPO = "DeragoLabs/derago-ai"; // sumber update resmi
let updUrl = "https://github.com/" + GH_REPO;
let updChecking = false;
async function runUpdateCheck(){
  if (updChecking) return;
  updChecking = true;
  $("#upd-result").innerHTML = '<span class="upd-muted">Memeriksa…</span>';
  $("#upd-open").hidden = true;
  try {
    const r = await invoke("check_update");
    updUrl = r.url || ("https://github.com/" + GH_REPO);
    if (r.has_update){
      $("#upd-result").innerHTML = `<span class="upd-new">Versi baru tersedia: <b>${esc(r.latest)}</b> — klik "Buka GitHub" untuk ambil.</span>`;
      $("#upd-dot").classList.remove("hidden");
    } else if (r.note){
      $("#upd-result").innerHTML = `<span class="upd-muted">${esc(r.note)}</span>`;
      $("#upd-dot").classList.add("hidden");
    } else {
      $("#upd-result").innerHTML = `<span class="upd-ok">Sudah versi terbaru${r.latest ? " (" + esc(r.latest) + ")" : ""}.</span>`;
      $("#upd-dot").classList.add("hidden");
    }
    $("#upd-open").hidden = false;
  } catch(e){
    $("#upd-result").innerHTML = `<span class="upd-warn">Gagal memeriksa: ${esc(String(e))}</span>`;
    $("#upd-open").hidden = false;
  }
  updChecking = false;
}
async function openUpdate(){
  try { const info = await invoke("get_update_info"); state.appVersion = info.current || state.appVersion || ""; } catch(e){}
  $("#upd-current").textContent = "v" + (state.appVersion || "—");
  $("#upd-repo-label").textContent = GH_REPO;
  showOverlay("ov-update");
  runUpdateCheck(); // otomatis, tanpa input
}
$("#update-btn").onclick = openUpdate;
document.querySelectorAll("[data-upd-close]").forEach(b => b.onclick = () => hideOverlay("ov-update"));
$("#upd-check").onclick = runUpdateCheck;
$("#upd-open").onclick = () => invoke("open_url", { url: updUrl });
// tanam repo ke backend + cek diam-diam saat start (nyalakan titik merah bila ada versi baru)
(async () => {
  try {
    await invoke("set_github_repo", { repo: GH_REPO });
    const info = await invoke("get_update_info"); state.appVersion = info.current || "";
    const r = await invoke("check_update"); if (r && r.has_update) $("#upd-dot").classList.remove("hidden");
  } catch(e){}
})();

$("#vw-add-goal").onclick = () => openVwForm("goals", "Tambah Goal", "Nama Goal");
$("#vw-add-target").onclick = () => openVwForm("task", "Tambah Target", "Nama tugas / target");
$("#vw-edit-agent2").onclick = () => openVwEdit("agent2", null, "Agent ke-2 — agent2.md");

async function loadVw(){
  let goals = [];
  try { goals = await invoke("vw_list", { kind: "goals" }); } catch(e){}
  const g = $("#vw-goals"); g.innerHTML = "";
  goals.forEach(it => {
    const b = el("div", "vw-goal clickable");
    b.innerHTML = `<i class="fa-regular fa-flag"></i><span>${esc(it.name)}</span><em>.md</em>`;
    b.onclick = () => openVwEdit("goals", it.id, "Goal — " + it.name);
    g.appendChild(b);
  });
  $("#vw-goals-empty").classList.toggle("hidden", goals.length > 0);
  // targets = tasks (JSON)
  let tasks = [];
  try { tasks = await invoke("vw_tasks_list"); } catch(e){}
  const tbl = $("#vw-targets"); tbl.innerHTML = "";
  tasks.forEach(t => {
    const row = el("div", "vw-task" + (t.done ? " done" : ""));
    row.innerHTML = `<button class="vt-check" title="Tandai selesai"><i class="fa-${t.done ? 'solid fa-square-check' : 'regular fa-square'}"></i></button><span class="vt-name">${esc(t.name)}</span><button class="vt-del" title="Hapus"><i class="fa-solid fa-xmark"></i></button>`;
    row.querySelector(".vt-check").onclick = async () => { await invoke("vw_task_toggle", { id: t.id }); await loadVw(); };
    row.querySelector(".vt-del").onclick = () => askConfirm("Hapus target ini?", "Tugas \"" + t.name + "\" akan dihapus.", async () => { await invoke("vw_task_delete", { id: t.id }); await loadVw(); }, null, "Hapus");
    tbl.appendChild(row);
  });
  $("#vw-targets-empty").classList.toggle("hidden", tasks.length > 0);
  $("#vw-stat-targets").textContent = tasks.length;
  $("#vw-stat-goals").textContent = goals.length;
}
$("#save-settings").onclick = async () => {
  const name = $("#set-name").value.trim(), theme = $("#set-theme").value, lang = $("#set-lang").value,
        voice = $("#set-voice").checked, model = $("#set-models").dataset.model, key = $("#set-key").value.trim();
  await invoke("set_profile", { profile: name });
  await invoke("set_theme", { theme });
  await invoke("set_language", { language: lang });
  await invoke("set_voice", { voice });
  await invoke("set_temperature", { value: parseFloat($("#set-temp").value) });
  const mt = parseInt($("#set-maxtok").value, 10); if (!isNaN(mt)) await invoke("set_max_tokens", { value: mt });
  await invoke("set_model", { model });
  if (key) { await invoke("set_key", { key }); loadBalance(); }
  const a2 = $("#set-agent2-key").value.trim();
  if (a2) await invoke("set_agent2_key", { key: a2 });
  await refreshConfig();
  applyVwGate();
  setDirty(false);
  hideOverlay("ov-settings");
  flash("Pengaturan disimpan.");
};

/* ---------- shared popup helpers ---------- */
function showOverlay(id){ $("#"+id).classList.remove("hidden"); }
function hideOverlay(id){ $("#"+id).classList.add("hidden"); }
let cfAction = null, cfCancel = null;
function askConfirm(title, msg, fn, onCancel, okLabel, opts){
  opts = opts || {};
  $("#cf-title").textContent = title; $("#cf-msg").textContent = msg;
  $("#cf-ok").textContent = okLabel || "Hapus";
  const wrap = document.querySelector("#ov-confirm .confirm-icon");
  wrap.querySelector("i").className = "fa-solid " + (opts.icon || "fa-triangle-exclamation");
  const danger = opts.danger !== false;              // default = destructive (red)
  wrap.classList.toggle("accent", !danger);
  $("#cf-ok").classList.toggle("cf-danger", danger);
  cfAction = fn; cfCancel = onCancel || null; showOverlay("ov-confirm");
}
function closeConfirm(cancelled){ hideOverlay("ov-confirm"); const c = cfCancel; cfAction = null; cfCancel = null; if (cancelled && c) c(); }
$("#cf-cancel").onclick = () => closeConfirm(true);
$("#cf-ok").onclick = async () => { const fn = cfAction; cfAction = null; cfCancel = null; hideOverlay("ov-confirm"); if (fn) await fn(); };
document.querySelectorAll(".overlay").forEach(ov => ov.addEventListener("click", (e) => {
  if (e.target !== ov) return;
  if (ov.id === "ov-confirm") closeConfirm(true); else ov.classList.add("hidden");
}));
document.addEventListener("keydown", (e) => {
  if (e.key !== "Escape") return;
  const open = document.querySelector(".overlay:not(.hidden)");
  if (!open) return;
  if (open.id === "ov-confirm") closeConfirm(true); else open.classList.add("hidden");
});

/* ---------- item editor popup (skill / memory) ---------- */
function openEditor(kind, item){
  $("#ed-kind").value = kind;
  const isMem = kind === "memory";
  const label = isMem ? "Memory" : "Skill";
  $("#ed-title").textContent = (item ? "Edit " : "Tambah ") + label;
  $("#ed-body-label").textContent = isMem ? "Memori (fakta yang diingat)" : "Instruksi";
  $("#ed-body").placeholder = isMem ? "Tulis fakta yang ingin diingat AI…" : "Tulis instruksi untuk AI saat skill ini aktif…";
  $("#ed-id").value = item ? (isMem ? item.id : item.file) : "";
  $("#ed-name").value = item ? (item.name || "") : "";
  $("#ed-desc").value = item ? (item.description || "") : "";
  $("#ed-body").value = item ? (isMem ? (item.text || "") : (item.body || "")) : "";
  $("#ed-delete").style.display = item ? "" : "none";
  // Remember the skill's current on/off state so editing never silently re-enables it.
  $("#ed-kind").dataset.enabled = (item && !isMem) ? String(item.enabled !== false) : "true";
  showOverlay("ov-editor");
  setTimeout(() => $("#ed-name").focus(), 40);
}
document.querySelectorAll("[data-ed-close]").forEach(b => b.onclick = () => hideOverlay("ov-editor"));
$("#ed-save").onclick = async () => {
  const kind = $("#ed-kind").value, id = $("#ed-id").value;
  const name = $("#ed-name").value.trim(), desc = $("#ed-desc").value.trim(), body = $("#ed-body").value;
  if (kind === "memory"){
    if (!body.trim() && !name){ flashEditor("Isi nama atau memorinya dulu."); return; }
    if (id) await invoke("update_memory", { id: Number(id), name, description: desc, text: body });
    else await invoke("add_memory", { name, description: desc, text: body || name });
    hideOverlay("ov-editor"); loadMemory();
  } else {
    let file = id;
    if (!file){ const sk = await invoke("create_skill", { name: name || "Skill Baru" }); file = sk.file; }
    const enabled = $("#ed-kind").dataset.enabled !== "false";
    await invoke("save_skill", { file, name: name || "Skill", description: desc, enabled, body });
    hideOverlay("ov-editor"); loadSkills();
  }
};
$("#ed-delete").onclick = () => {
  const kind = $("#ed-kind").value, id = $("#ed-id").value;
  const label = kind === "memory" ? "memory" : "skill";
  askConfirm("Hapus " + label + "?", "Item ini akan dihapus permanen dan tidak dapat dikembalikan.", async () => {
    if (kind === "memory") await invoke("delete_memory", { id: Number(id) });
    else await invoke("delete_skill", { file: id });
    hideOverlay("ov-editor");
    kind === "memory" ? loadMemory() : loadSkills();
  });
};
function flashEditor(msg){ const t = $("#ed-title"); const old = t.textContent; t.dataset.warn = msg; t.textContent = msg; setTimeout(() => { t.textContent = old; }, 1400); }

/* skills (in-place page, editor is a popup) */
async function loadSkills(){
  const skills = await invoke("list_skills");
  const box = $("#skills-list"); box.innerHTML = "";
  if (!skills.length) box.innerHTML = `<div class="desc">Belum ada skill. Klik "Skill baru" untuk menambah.</div>`;
  for (const sk of skills){
    const row = el("div","list-item");
    row.innerHTML = `<label class="switch"><input type="checkbox" ${sk.enabled?"checked":""}><span class="track"></span></label>
      <div class="grow"><div class="name">${esc(sk.name)}</div><div class="sub">${esc(sk.description||"")}</div></div>
      <button class="btn ghost" data-e title="Edit"><i class="fa-solid fa-pen"></i></button>
      <button class="btn ghost danger" data-d title="Hapus"><i class="fa-solid fa-trash"></i></button>`;
    row.querySelector("input").onchange = (e) => invoke("save_skill", { file: sk.file, name: sk.name, description: sk.description, enabled: e.target.checked, body: sk.body });
    row.querySelector("[data-e]").onclick = () => openEditor("skill", sk);
    row.querySelector("[data-d]").onclick = () => askConfirm("Hapus skill?", `"${sk.name}" akan dihapus permanen.`, () => invoke("delete_skill", { file: sk.file }).then(loadSkills));
    box.appendChild(row);
  }
}
$("#skill-new").onclick = () => openEditor("skill", null);

/* memory (in-place page, editor is a popup) */
async function loadMemory(){
  const mems = await invoke("list_memories");
  const box = $("#mem-list"); box.innerHTML = "";
  if (!mems.length) box.innerHTML = `<div class="desc">Belum ada memory. Klik "Memory baru", atau minta AI mengingat sesuatu.</div>`;
  for (const m of mems){
    const row = el("div","list-item");
    const title = m.name ? esc(m.name) : esc((m.text||"").slice(0, 60));
    const sub = m.name ? (esc(m.description || m.text || "")) : esc(m.description || "");
    row.innerHTML = `<label class="switch"><input type="checkbox" ${m.enabled?"checked":""}><span class="track"></span></label>
      <div class="grow"><div class="name">${title}</div><div class="sub" style="white-space:normal;">${sub}</div></div>
      <button class="btn ghost" data-e title="Edit"><i class="fa-solid fa-pen"></i></button>
      <button class="btn ghost danger" data-d title="Hapus"><i class="fa-solid fa-trash"></i></button>`;
    row.querySelector("input").onchange = (e) => invoke("set_memory_enabled", { id: m.id, on: e.target.checked });
    row.querySelector("[data-e]").onclick = () => openEditor("memory", m);
    row.querySelector("[data-d]").onclick = () => askConfirm("Hapus memory?", "Fakta ini akan dihapus permanen.", () => invoke("delete_memory", { id: m.id }).then(loadMemory));
    box.appendChild(row);
  }
}
$("#mem-new").onclick = () => openEditor("memory", null);

/* ---------- config / theme ---------- */
async function refreshConfig(){
  state.cfg = await invoke("get_config");
  document.documentElement.setAttribute("data-theme", state.cfg.theme === "light" ? "light" : "dark");
  applyI18n(state.cfg.language || "id");
  fillProfile();
  loadBalance();
  $("#vw-btn").classList.toggle("hidden", !(state.cfg.virtual_workspace && state.cfg.has_agent2));
  $("#mic-btn").classList.toggle("hidden", !state.cfg.voice);
  buildModelPicker();
  const pv = $("#provider");
  if (pv){
    pv.value = state.cfg.provider || "deepseek";
    if (pv._csRender) pv._csRender();
    pv.onchange = () => {
      if (pv.value !== "deepseek"){ pv.value = "deepseek"; if (pv._csRender) pv._csRender(); flash("Penyedia lain masih Coming soon."); }
      else invoke("set_provider", { provider: "deepseek" });
    };
  }
}

/* ---------- events from backend ---------- */
listen("stream:reasoning", (e) => { ensureReasoningBlock(); state.reasoningRaw += e.payload; renderReasoning(); });
listen("stream:token", (e) => { ensureTextBlock(); state.curRaw += e.payload; renderCur(true); });
listen("stream:done", (e) => {
  const p = e.payload || {};
  closeTextBlock(); removeTyping();
  state.streaming = false; setSendMode(false);
  if (p.total_tokens){
    const rate = (state.cfg.model || "").includes("pro") ? 1.2 : 0.4; // ≈ USD per 1 juta token (estimasi)
    const cost = p.total_tokens / 1e6 * rate;
    $("#tokens").textContent = `${p.total_tokens} token · ≈ $${cost.toFixed(4)}`;
  }
  $("#status").textContent = p.learned ? ("Tersimpan " + p.learned + " fakta ke memory.") : "";
  loadConvos();
});
listen("stream:error", (e) => { $("#status").textContent = "⚠ " + e.payload; state.streaming = false; setSendMode(false); closeTextBlock(); removeTyping(); });
listen("tool:request", (e) => addToolCard(e.payload));
listen("tool:running", () => {
  const card = Object.values(state.toolCards).reverse().find(c => !c.dataset.done);
  if (!card) return;
  const a = card.querySelector(".actions");
  if (a) a.innerHTML = `<span class="running"><span class="spin"></span> sedang berjalan…</span>`;
  $("#status").textContent = "";
});
listen("tool:result", (e) => toolResult(e.payload));

/* ---------- attachments ---------- */
function renderAttachments(){
  const box = $("#attachments"); box.innerHTML = "";
  state.attachments.forEach((p, i) => {
    const chip = el("div","chip"); chip.title = p;
    const name = p.split(/[\\/]/).pop();
    chip.innerHTML = `<i class="fa-solid fa-file"></i> <span>${esc(name)}</span> <button class="chip-x" title="Buang"><i class="fa-solid fa-xmark"></i></button>`;
    chip.querySelector(".chip-x").onclick = () => { state.attachments.splice(i, 1); renderAttachments(); };
    box.appendChild(chip);
  });
}
function addAttachments(paths){
  for (const p of paths){ if (p && !state.attachments.includes(p)) state.attachments.push(p); }
  renderAttachments();
}
$("#attach-btn").onclick = async () => {
  try {
    const sel = await invoke("plugin:dialog|open", { options: { multiple: true, directory: false } });
    if (sel) addAttachments(Array.isArray(sel) ? sel : [sel]);
  } catch(e){ flash("Gagal buka dialog: " + e); }
};
listen("tauri://drag-drop", (e) => { const paths = (e.payload && e.payload.paths) || []; if (paths.length) addAttachments(paths); });

// Pause auto-scroll when the user scrolls up; resume when back near the bottom.
$("#scroll").addEventListener("scroll", () => { state.stick = nearBottom(); });

/* ---------- workspace (header folder button = same as the chip) ---------- */
$("#ws-btn").onclick = folderAction;

/* ---------- export ---------- */
$("#export-btn").onclick = async () => {
  if (state.convo == null){ flash("Buka sebuah obrolan dulu."); return; }
  try { const path = await invoke("export_chat", { convoId: state.convo }); flash("Diekspor ke: " + path); }
  catch(e){ flash("Gagal ekspor: " + e); }
};

/* ---------- composer ---------- */
const ta = $("#input");
const comp = document.querySelector(".composer");
// Hidden mirror measured at the *inline* textarea width, so the expand/collapse
// decision never flip-flops when the layout itself changes width.
const mirror = document.createElement("div");
mirror.style.cssText = "position:absolute;visibility:hidden;top:-9999px;left:-9999px;white-space:pre-wrap;word-break:break-word;";
document.body.appendChild(mirror);
let inlineW = 0;
function captureInlineWidth(){ if (!comp.classList.contains("expanded")) inlineW = ta.clientWidth; }
function needsExpand(){
  if (ta.value.indexOf("\n") >= 0) return true;
  if (!inlineW) inlineW = ta.clientWidth;
  const cs = getComputedStyle(ta);
  mirror.style.font = cs.font;
  mirror.style.lineHeight = cs.lineHeight;
  mirror.style.width = inlineW + "px";
  mirror.textContent = ta.value || " ";
  return mirror.scrollHeight > parseFloat(cs.lineHeight) * 1.6;
}
function growInput(){
  if (!ta.value){ ta.style.height = ""; comp.classList.remove("expanded"); return; } // empty → 1-line, inline beside 📎
  comp.classList.toggle("expanded", needsExpand());
  ta.style.height = "auto";
  ta.style.height = Math.min(ta.scrollHeight, Math.round(window.innerHeight * 0.45)) + "px";
}
ta.addEventListener("input", growInput);
window.addEventListener("resize", () => { captureInlineWidth(); growInput(); });
// model dropdown open/close
$("#model-btn").onclick = (e) => { e.stopPropagation(); const open = !$("#model-menu").classList.contains("hidden"); closeAllDropdowns(); if (!open) $("#model-menu").classList.remove("hidden"); };
document.addEventListener("click", () => closeAllDropdowns());
document.addEventListener("keydown", (e) => { if (e.key === "Escape") closeAllDropdowns(); });
// consistent rounded dropdowns for agent + settings selects
enhanceSelect($("#provider"), { up: true, cls: "agent" });
enhanceSelect($("#set-theme"));
enhanceSelect($("#set-lang"));
ta.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.shiftKey){ e.preventDefault(); doSend(); } });
$("#newchat").onclick = newChat;
setSendMode(false);

/* ---------- voice dictation (mic → text) ---------- */
let recog = null, recognizing = false, micGranted = false;
(function voiceSetup(){
  const mic = $("#mic-btn");
  const SR = window.SpeechRecognition || window.webkitSpeechRecognition;
  if (!SR) mic.dataset.unsupported = "1";

  function startDictation(){
    recog = new SR();
    recog.lang = (state.cfg.language === "en") ? "en-US" : "id-ID";
    recog.interimResults = true;
    recog.continuous = false;
    const base = ta.value;
    const show = (on) => { mic.classList.toggle("rec", on); $("#listening").classList.toggle("hidden", !on); };
    recog.onstart = () => { recognizing = true; show(true); };
    recog.onend = () => { recognizing = false; show(false); };
    recog.onerror = (e) => { recognizing = false; show(false); flash(e.error === "not-allowed" ? "Izin mikrofon ditolak." : "Dikte gagal."); };
    recog.onresult = (e) => {
      let txt = ""; for (let i = 0; i < e.results.length; i++) txt += e.results[i][0].transcript;
      ta.value = (base ? base.replace(/\s*$/, "") + " " : "") + txt;
      ta.dispatchEvent(new Event("input"));
    };
    try { recog.start(); } catch { recognizing = false; mic.classList.remove("rec"); }
  }

  mic.onclick = () => {
    if (mic.dataset.unsupported){ flash("Dikte suara tidak didukung di versi ini."); return; }
    if (recognizing){ try { recog.stop(); } catch {} return; }
    if (!micGranted){
      // Branded, centered confirmation — replaces WebView2's own prompt.
      askConfirm(
        "DERAGO AI ingin memakai mikrofon Anda",
        "Izinkan DERAGO AI mengakses mikrofon untuk menulis pesan lewat suara (dikte).",
        () => { micGranted = true; startDictation(); },
        null, "Izinkan", { icon: "fa-microphone", danger: false }
      );
      return;
    }
    startDictation();
  };
})();

/* ---------- init ---------- */
(async function init(){
  await refreshConfig();
  await loadConvos();
  showEmpty();
  setFolderLabel();
  if (!state.cfg.has_key) showOnboarding();
  ta.focus();
})();
