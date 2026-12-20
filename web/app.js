// 控制台前端（Rust 版精简）
async function j(u, o) {
  const r = await fetch(u, o);
  if (r.status === 401 && !u.startsWith('/api/auth/')) showLogin();
  return r.json();
}
function post(u, body) {
  return j(u, { method: 'POST', headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify(body || {}) });
}
function esc(s) {
  return String(s ?? '').replace(/[&<>"]/g,
    c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
}
let toastTimer = null;
function toast(text) {
  const el = document.getElementById('toast');
  el.textContent = text;
  el.classList.add('show');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.classList.remove('show'), 2600);
}
function toggleTheme() {
  const cur = document.documentElement.dataset.theme === 'light' ? 'dark' : 'light';
  document.documentElement.dataset.theme = cur;
  localStorage.setItem('theme', cur); reloadPluginFrame();
  syncThemeBtn();
}
function syncThemeBtn() {
  document.cookie = "xiaoai_theme=" + (document.documentElement.dataset.theme || "dark") + ";path=/;max-age=31536000";
  document.getElementById('themeBtn').innerHTML = document.documentElement.dataset.theme === 'light' ? `<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/></svg>` : `<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41"/></svg>`;
}
/* ---------- 自绘下拉框（不用浏览器原生弹窗） ---------- */
const ddState = {};
function ddInit(id, options, value, onChange) {
  ddState[id] = { options: options || [], value: value ?? '',
                  onChange: onChange || null };
  ddRender(id);
}
function ddRender(id) {
  const st = ddState[id], el = document.getElementById(id);
  if (!st || !el) return;
  const cur = st.options.find(o => o.value === st.value);
  el.innerHTML =
    '<button type="button" class="dd-btn">' +
    '<span class="dd-label">' + esc(cur ? cur.label : '请选择') + '</span>' +
    '<span class="dd-arrow">▾</span></button>' +
    '<div class="dd-menu">' + st.options.map(o =>
      '<div class="dd-opt' + (o.value === st.value ? ' selected' : '') +
      '" data-value="' + esc(o.value) + '">' +
      '<span>' + esc(o.label) + '</span>' +
      (o.value === st.value ? '<span class="dd-check">✓</span>' : '') +
      '</div>').join('') + '</div>';
  el.querySelector('.dd-btn').onclick = e => {
    e.stopPropagation();
    const wasOpen = el.classList.contains('open');
    document.querySelectorAll('.dd.open')
      .forEach(d => d.classList.remove('open'));
    if (!wasOpen) el.classList.add('open');
  };
  el.querySelectorAll('.dd-opt').forEach(opt => {
    opt.onclick = e => {
      e.stopPropagation();
      el.classList.remove('open');
      if (st.value !== opt.dataset.value) {
        st.value = opt.dataset.value;
        ddRender(id);
        if (st.onChange) st.onChange(st.value);
      }
    };
  });
}
function ddGet(id) { return ddState[id] ? ddState[id].value : ''; }
function ddSet(id, value) {
  if (!ddState[id]) return;
  ddState[id].value = value;
  ddRender(id);
}
function ddSetOptions(id, options, value) {
  if (!ddState[id]) ddState[id] = { onChange: null };
  ddState[id].options = options;
  if (value !== undefined) ddState[id].value = value;
  ddRender(id);
}
document.addEventListener('click', () =>
  document.querySelectorAll('.dd.open')
    .forEach(d => d.classList.remove('open')));
document.addEventListener('keydown', e => {
  if (e.key === 'Escape')
    document.querySelectorAll('.dd.open')
      .forEach(d => d.classList.remove('open'));
});


/* ---------- 明暗主题 ---------- */
/* ---------- 登录 ---------- */
function showLogin() { document.getElementById('loginMask').style.display = 'flex'; }
function hideLogin() { document.getElementById('loginMask').style.display = 'none'; }
async function doLogin() {
  const r = await post('/api/auth/login',
    { password: document.getElementById('loginPw').value });
  if (r.ok) { hideLogin(); loadAll(); }
  else document.getElementById('loginMsg').textContent = r.error || '登录失败';
}
async function doLogout() { await post('/api/auth/logout'); showLogin(); }
async function changePassword() {
  const r = await post('/api/auth/password', {
    old: document.getElementById('oldPw').value,
    new: document.getElementById('newPw').value });
  document.getElementById('pwMsg').textContent = r.ok ? '已修改' : '失败：' + r.error;
}
/* ---------- 导航 ---------- */
let currentPage = 'overview';
const pageLoaders = {
  overview: () => loadStatus(),
  history: () => loadHistory(),
  models: () => { loadConfig(); loadProviders(); },
  memory: () => loadMemory(),
  plugins: () => loadPlugins(),
  music: () => { loadMusic(); loadNav(); },
  speaker: () => { loadEnabled(); loadExceptions(); loadSpeaker(); loadPrompt();  },
};
document.querySelectorAll('.nav button').forEach(b => {
  b.onclick = () => {
    document.querySelectorAll('.nav button').forEach(x => x.classList.remove('active'));
    b.classList.add('active');
    currentPage = b.dataset.page;
    document.querySelectorAll('.page').forEach(p => p.classList.remove('active'));
    document.getElementById('page-' + currentPage).classList.add('active');
    pageLoaders[currentPage]();
  };
});
function fmtUptime(s) {
  s = Math.floor(s || 0);
  const d = Math.floor(s / 86400), h = Math.floor(s % 86400 / 3600),
        m = Math.floor(s % 3600 / 60);
  return (d ? d + '天 ' : '') + h + '小时 ' + m + '分';
}
/* ---------- 总览 ---------- */
async function loadStatus() {
  const s = await j('/api/status');
  try { const m = await j('/api/music/status'); window._musicCard = m.title ? '《' + m.title + '》' : '未播放'; } catch(e) {}
  if (!s.ok) return;
  document.getElementById('stats').innerHTML = [
    ['运行时间', fmtUptime(s.uptime_s)],
    ['主模型', s.primary || '-'],
    ['音乐', window._musicCard || '未播放'],
    ['长期记忆', s.memory_lines + ' 条'],
    ['今日 Token', s.tokens ? (s.tokens.today_prompt + s.tokens.today_completion).toLocaleString() : '-'],
    ['累计 Token', s.tokens ? (s.tokens.total_prompt + s.tokens.total_completion).toLocaleString() : '-'],
  ].map(([k, v]) => `<div class="card stat"${({音乐:'music',主模型:'models',长期记忆:'memory',运行时间:'speaker'}[k] ? ' style="cursor:pointer" onclick="goPage(&quot;'+({音乐:'music',主模型:'models',长期记忆:'memory',运行时间:'speaker'}[k])+'&quot;)"' : '')}><div class="stat-v">${esc(v)}</div><div class="lbl">${k}</div></div>`).join('');
}
/* ---------- 对话历史 ---------- */
let histCur = 1, histPages = 1, histKeyword = '';
async function loadHistory() {
  const h = await j('/api/history?page=' + histCur + '&size=10' +
    (histKeyword ? '&keyword=' + encodeURIComponent(histKeyword) : ''));
  histCur = h.page; histPages = h.pages;
  document.getElementById('hist').innerHTML = h.items.map(e =>
    `<tr><td class="time"><span class="d">${esc((e.time || '').slice(0, 10))}</span> ` +
    `<span class="t">${esc((e.time || '').slice(11))}</span></td>
     <td><b>我：</b>${esc(e.user)}<br><b>助手：</b>${esc(e.reply)}</td>
     <td class="mut">${esc(e.model || '')}<br>${(e.prompt_tokens||0)}+${(e.completion_tokens||0)} tok<br>${e.latency_s ?? '-'}s${e.tools && e.tools.length ? '<br>' + esc(e.tools.join(', ')) : ''}</td></tr>`
  ).join('') || '<tr><td colspan="3" class="mut">暂无记录</td></tr>';
  document.getElementById('histInfo').textContent =
    '第 ' + h.page + ' / ' + h.pages + ' 页，共 ' + h.total + ' 条';
  document.getElementById('histPrev').disabled = h.page <= 1;
  document.getElementById('histNext').disabled = h.page >= h.pages;
}
function histSearch() {
  histKeyword = document.getElementById('histKeyword').value.trim();
  histCur = 1;
  loadHistory();
}
function histPage(d) {
  histCur = Math.min(Math.max(1, histCur + d), histPages);
  loadHistory();
}
/* ---------- 模型配置 ---------- */
async function loadConfig() {
  const cfg = await j('/api/config');
  const opts = cfg.available.map(m => ({ value: m, label: m }));
  ddInit('primary', opts, cfg.primary || '');
  ddInit('fallback', opts, cfg.fallback || '');
}
async function loadProviders() {
  const r = await j('/api/providers');
  document.getElementById('providerList').innerHTML =
    (r.providers || []).map(p =>
      `<div class="mem-row" style="align-items:center">
        <div style="flex:1;min-width:0">
          <b>${esc(p.name)}</b>
          <span class="mut">${p.key_configured ? '· Key 已配置' : '· 未配 Key'}</span>
          <div class="mut" style="word-break:break-all">${esc(p.base_url)}</div>
          <div class="mut">${esc(p.models.join(', '))}</div>
        </div>
        <button class="gray" onclick='openProvider(${JSON.stringify(p).replace(/'/g, "&#39;")})'>编辑</button>
        <button class="gray" onclick="deleteProvider('${esc(p.name)}')"><svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"/><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/></svg>删除</button>
      </div>`).join('') || '<div class="mut">暂无</div>';
}
function openProvider(p) {
  document.getElementById('providerMask').style.display = 'flex';
  document.getElementById('providerFormTitle').textContent =
    p ? '编辑 Provider' : '新增 Provider';
  document.getElementById('pvName').value = p ? p.name : '';
  document.getElementById('pvName').disabled = !!p;
  document.getElementById('pvBase').value = p ? p.base_url : '';
  document.getElementById('pvKey').value = '';
  document.getElementById('pvModels').value = p ? p.models.join(', ') : '';
  document.getElementById('pvMsg').textContent = '';
}
function closeProvider() {
  document.getElementById('providerMask').style.display = 'none';
}
async function saveProvider() {
  const r = await post('/api/providers', {
    action: 'save',
    name: document.getElementById('pvName').value,
    base_url: document.getElementById('pvBase').value,
    api_key: document.getElementById('pvKey').value,
    models: document.getElementById('pvModels').value,
  });
  if (r.ok) {
    closeProvider();
    toast('Provider 已保存');
    loadProviders(); loadConfig();
  } else {
    document.getElementById('pvMsg').textContent = '失败：' + r.error;
  }
}
async function deleteProvider(name) {
  if (!confirm('删除 Provider「' + name + '」？')) return;
  const r = await post('/api/providers', { action: 'delete', name });
  if (r.ok) { toast('已删除'); loadProviders(); loadConfig(); }
}
async function saveModels() {
  const r = await post('/api/config',
    { primary: ddGet('primary'), fallback: ddGet('fallback') });
  document.getElementById('modelMsg').textContent = r.ok ? '已保存' : '失败';
  if (r.ok) toast('模型已保存');
}
/* ---------- 长期记忆 ---------- */
const MEM_PAGE_SIZE = 20;
let memLines = [], memPage = 1;
function memoryRow(text, idx) {
  const row = document.createElement('div');
  row.className = 'mem-row';
  const no = document.createElement('span');
  no.className = 'mem-no';
  no.textContent = idx + 1;
  const input = document.createElement('textarea');
  input.rows = 1;
  input.value = text;
  input.placeholder = '一条记忆…';
  const del = document.createElement('button');
  del.className = 'mem-del';
  del.textContent = '✕';
  del.onclick = () => {
    syncMemPage();
    memLines.splice(idx, 1);
    renderMemory();
    document.getElementById('memMsg').textContent = '已删除一行，点保存生效';
  };
  row.append(no, input, del);
  return row;
}
function syncMemPage() {
  const start = (memPage - 1) * MEM_PAGE_SIZE;
  document.querySelectorAll('#memoryList textarea').forEach((t, i) => {
    memLines[start + i] = t.value;
  });
}
function renderMemory() {
  const pages = Math.max(1, Math.ceil(memLines.length / MEM_PAGE_SIZE));
  memPage = Math.min(memPage, pages);
  const list = document.getElementById('memoryList');
  list.innerHTML = '';
  const start = (memPage - 1) * MEM_PAGE_SIZE;
  memLines.slice(start, start + MEM_PAGE_SIZE)
    .forEach((l, i) => list.appendChild(memoryRow(l, start + i)));
  if (!memLines.length) list.appendChild(memoryRow('', 0));
  document.getElementById('memPager').innerHTML =
    '<button class="gray" ' + (memPage <= 1 ? 'disabled' : '') +
    ' onclick="memGo(' + (memPage - 1) + ')">上一页</button>' +
    '<span class="mut">第 ' + memPage + ' / ' + pages + ' 页，共 ' +
    memLines.length + ' 条</span>' +
    '<button class="gray" ' + (memPage >= pages ? 'disabled' : '') +
    ' onclick="memGo(' + (memPage + 1) + ')">下一页</button>';
}
function memGo(page) { syncMemPage(); memPage = page; renderMemory(); }
function addMemoryRow() {
  syncMemPage();
  memLines.push('');
  memPage = Math.ceil(memLines.length / MEM_PAGE_SIZE);
  renderMemory();
  const tas = document.querySelectorAll('#memoryList textarea');
  tas[tas.length - 1].focus();
}
async function loadMemory() {
  const r = await j('/api/memory');
  memLines = (r.content || '').split('\n')
    .map(l => l.replace(/^-\s*/, '').trim()).filter(Boolean);
  memPage = 1;
  renderMemory();
}
async function saveMemory() {
  syncMemPage();
  const lines = memLines.map(l => (l || '').trim()).filter(Boolean);
  const r = await post('/api/memory',
    { content: lines.map(l => '- ' + l).join('\n') });
  document.getElementById('memMsg').textContent =
    r.ok ? '已保存' : '失败：' + r.error;
  if (r.ok) { toast('记忆已保存'); loadMemory(); }
}
/* ---------- 音箱 ---------- */
async function loadSpeaker() {}
function loadAll() { pageLoaders[currentPage](); renderPluginPages(); }
syncThemeBtn();
(async () => {
  const r = await j('/api/auth/status');
  if (r.authed) loadAll(); else showLogin();
})();

async function loadPrompt() {
  const r = await j("/api/prompt");
  if (r && r.prompt !== undefined) document.getElementById('promptText').value = r.prompt;
}
async function savePrompt() {
  const prompt = document.getElementById('promptText').value;
  const r = await post("/api/prompt", {prompt});
  document.getElementById('promptMsg').textContent = r && r.ok ? '已保存，下一句生效' : '保存失败';
}
async function resetPrompt() {
  const r = await post("/api/prompt", {prompt:""});
  if (r && r.ok) { await loadPrompt(); document.getElementById('promptMsg').textContent = '已恢复默认'; }
}


/* ---------- 图表 ---------- */
const sysHist = [];
let sysTimer = null;
function drawBars(id, data) {
  const c = document.getElementById(id); if (!c) return;
  const dpr = window.devicePixelRatio || 1;
  const w = c.clientWidth, h = 160;
  c.width = w * dpr; c.height = h * dpr;
  const x = c.getContext('2d'); x.scale(dpr, dpr);
  const dark = document.documentElement.dataset.theme !== 'light';
  x.fillStyle = dark ? '#8b93a7' : '#667085'; x.font = '10px sans-serif';
  if (!data.length) { x.fillText('暂无数据', 8, 20); return; }
  const max = Math.max(...data.map(d => d.tokens), 1);
  // 纵轴刻度：0/25/50/75/100%
  x.strokeStyle = dark ? '#2a2f3d' : '#e4e7ec'; x.lineWidth = 1;
  x.fillStyle = dark ? '#8b93a7' : '#667085'; x.textAlign = 'right';
  [0, .25, .5, .75, 1].forEach(f => {
    const y = h - 24 - (h - 40) * f;
    x.beginPath(); x.moveTo(44, y); x.lineTo(w - 4, y); x.stroke();
    const v = Math.round(max * f);
    x.fillText(v >= 10000 ? (v/10000).toFixed(1) + '万' : v.toLocaleString(), 42, y + 3);
  });
  x.textAlign = 'left';
  const bw = Math.max(2, (w - 54) / data.length - 2);
  data.forEach((d, i) => {
    const bh = (h - 40) * d.tokens / max;
    x.fillStyle = '#4f8cff';
    x.fillRect(46 + i * (bw + 2), h - 24 - bh, bw, bh);
  });
  x.fillStyle = dark ? '#8b93a7' : '#667085';
  x.fillText(data[0].date.slice(5), 46, h - 8);
  const last = data[data.length - 1].date.slice(5);
  x.fillText(last, w - 34, h - 8);
}
function drawSys() {
  const c = document.getElementById('sysChart'); if (!c) return;
  const dpr = window.devicePixelRatio || 1;
  const w = c.clientWidth, h = 160;
  c.width = w * dpr; c.height = h * dpr;
  const x = c.getContext('2d'); x.scale(dpr, dpr);
  const dark = document.documentElement.dataset.theme !== 'light';
  x.strokeStyle = dark ? '#2a2f3d' : '#e4e7ec'; x.lineWidth = 1;
  x.fillStyle = dark ? '#8b93a7' : '#667085'; x.font = '10px sans-serif';
  x.textAlign = 'right';
  [0, 25, 50, 75, 100].forEach(v => {
    const y = h - 16 - (h - 32) * v / 100;
    x.beginPath(); x.moveTo(34, y); x.lineTo(w - 4, y); x.stroke();
    x.fillText(v + '%', 32, y + 3);
  });
  x.textAlign = 'left';
  const line = (key, color) => {
    x.strokeStyle = color; x.lineWidth = 1.6; x.beginPath();
    sysHist.forEach((p, i) => {
      const px = 36 + (w - 42) * i / 59;
      const py = h - 16 - (h - 32) * Math.min(p[key], 100) / 100;
      i ? x.lineTo(px, py) : x.moveTo(px, py);
    });
    x.stroke();
  };
  line('cpu', '#4f8cff'); line('mem', '#f2994a');
  x.fillStyle = '#4f8cff'; x.fillText('CPU', 38, 12);
  x.fillStyle = '#f2994a'; x.fillText('内存', 68, 12);
}
async function pollSys() {
  if (currentPage !== 'overview') return;
  const s = await j('/api/status');
  if (!s.ok || !s.sys) return;
  sysHist.push({cpu: s.sys.cpu_pct, mem: s.sys.mem_pct});
  const te = document.getElementById('cpuTemp');
  if (te && s.sys.temp_c != null) {
    const t = s.sys.temp_c;
    te.textContent = t.toFixed(0) + '°C';
    te.style.color = t < 75 ? '#3fb950' : t <= 85 ? '#d29922' : '#f85149';
  }
  if (sysHist.length > 60) sysHist.shift();
  drawSys();
  document.getElementById('sysInfo').textContent =
    `CPU ${s.sys.cpu_pct}% · 内存 ${s.sys.mem_pct}%（${s.sys.mem_used_mb}/${s.sys.mem_total_mb} MB）`;
  if (s.tokens && s.tokens.daily) drawBars('tokenChart', s.tokens.daily);
}
pollSys();
setInterval(pollSys, 2000);

async function extractMemory(){toast("提炼中…");const r=await post("/api/memory/extract",{});toast(r.ok?("提炼完成，新增 "+r.added+" 条"):("提炼失败："+r.error));loadMemory();}

let agentEnabled=true;
async function loadEnabled(){const r=await j("/api/enabled");agentEnabled=r.enabled!==false;renderEnabled();}
function renderEnabled(){const b=document.getElementById("enabledBtn");if(b)b.textContent=agentEnabled?"已开启（点击关闭，恢复原厂）":"已关闭（点击开启助手）";}
async function toggleEnabled(){const r=await post("/api/enabled",{enabled:!agentEnabled});agentEnabled=r.enabled;renderEnabled();toast(agentEnabled?"助手已开启":"已恢复原厂小爱");}

function fmtT(s){s=Math.floor(s||0);return Math.floor(s/60)+":"+String(s%60).padStart(2,"0");}
async function loadMusic(){
  const m=await j("/api/music/status");
  document.getElementById("musicTitle").textContent=m.title?("《"+m.title+"》"):"未播放";
  document.getElementById("musicMeta").textContent=m.title?((m.artist||"")+" · "+(m.source||"")+(m.playing?" · 播放中":" · 已暂停")):"";
  document.getElementById("musicElapsed").textContent=fmtT(m.elapsed);
  document.getElementById("musicDuration").textContent=fmtT(m.duration);
  const pr=document.getElementById("musicProgress");
  pr.value=m.duration?Math.min(100,m.elapsed/m.duration*100):0;
}
async function musicCtl(a){await post("/api/music/control",{action:a});setTimeout(loadMusic,600);}
setInterval(()=>{if(document.getElementById("page-music").classList.contains("active"))loadMusic();},2000);

function fmtT(s){s=Math.floor(s||0);return Math.floor(s/60)+":"+String(s%60).padStart(2,"0");}
let musicDur=0;
async function loadMusic(){
  const m=await j("/api/music/status");
  musicDur=m.duration||0;
  document.getElementById("nowPlaying").textContent=m.title?("《"+m.title+"》"):"未播放";
  document.getElementById("nowArtist").textContent=m.artist||"";
  document.getElementById("trackPos").textContent=m.title?((m.source||"")+(m.playing?" · 播放中":" · 已暂停")):"";
  document.getElementById("elapsed").textContent=fmtT(m.elapsed);
  document.getElementById("duration").textContent=fmtT(m.duration);
  const bar=document.getElementById("seekBar");
  const pct=m.duration?Math.min(100,m.elapsed/m.duration*100):0;
  bar.value=pct; bar.style.setProperty("--fill",pct+"%");
  bar.disabled=!m.title;
  document.getElementById("disc").classList.toggle("spinning",!!m.playing);
  document.getElementById("toggleBtn").textContent=m.playing?"⏸":"▶";
  document.getElementById("loopBtn").classList.toggle("on",!!m.loop);
}
async function musicCtl(a){
  const body={action:a};
  if(a==="play")body.query=document.getElementById("musicQuery").value.trim();
  const r=await post("/api/music/control",body);
  if(r.msg)document.getElementById("musicMsg").textContent=r.msg;
  setTimeout(loadMusic,700);
}
async function musicSeek(pct){
  if(!musicDur)return;
  await post("/api/music/control",{action:"seek",offset:Math.floor(musicDur*pct/100)});
  setTimeout(loadMusic,700);
}
setInterval(()=>{if(document.getElementById("page-music").classList.contains("active"))loadMusic();},2000);

async function loadNav(){
  const n=await j("/api/navidrome");
  document.getElementById("navBase").value=n.base||"";
  document.getElementById("navUser").value=n.user||"";
  document.getElementById("navPass").placeholder=n.password_set?"已设置，留空不改":"";
}
async function saveNav(){
  const r=await post("/api/navidrome",{
    base:document.getElementById("navBase").value.trim(),
    user:document.getElementById("navUser").value.trim(),
    password:document.getElementById("navPass").value});
  document.getElementById("navMsg").textContent=r.ok?"已保存":"保存失败";
  document.getElementById("navPass").value="";
  loadNav();
}

function goPage(name){
  currentPage=name;
  document.querySelectorAll(".nav button").forEach(b=>
    b.classList.toggle("active",b.dataset.page===name));
  document.querySelectorAll(".page").forEach(pg=>pg.classList.remove("active"));
  document.getElementById("page-"+name).classList.add("active");
  if(pageLoaders[name])pageLoaders[name]();
}


async function pollEnabled(){
  const r=await j("/api/enabled");
  if(!r)return;
  const on=r.enabled!==false;
  document.getElementById("brandState").textContent=on?"助手已开启":"助手已关闭";
  document.getElementById("brandDot").className="dot "+(on?"on":"off");
}
pollEnabled(); setInterval(pollEnabled,5000);

async function loadExceptions(){
  const r=await j("/api/exceptions");
  if(r&&r.exceptions)document.getElementById("excText").value=r.exceptions.join("\n");
}
async function saveExceptions(){
  const exceptions=document.getElementById("excText").value.split("\n").map(s=>s.trim()).filter(Boolean);
  const r=await post("/api/exceptions",{exceptions});
  document.getElementById("excMsg").textContent=r&&r.ok?"已保存，下一句生效":"保存失败";
}

async function loadPlugins(){
  const r=await j("/api/plugins"); const el=document.getElementById("pluginList");
  if(!r.ok||!r.plugins.length){el.innerHTML='<div class="card"><p class="hint">暂无插件</p></div>';return;}
  el.innerHTML='<div class="plugin-grid">'+r.plugins.map(p=>{
    const trig=(p.triggers||[]).map(t=>t.match).join("、");
    const tools=(p.tools||[]).map(t=>t.name).join("、");
    const sch=(p.schedules||[]).map(t=>t.time).join("、");
    const meta=[trig?"触发词："+trig:"",tools?"LLM 工具："+tools:"",sch?"定时："+sch:""]
      .filter(Boolean).join(" · ");
    return `<div class="plugin-card">
      <div class="plugin-head"><h3>${esc(p.name||p.dir)} <span class="plugin-size">${p.size_bytes>=1048576?(p.size_bytes/1048576).toFixed(1)+"MB":Math.max(1,Math.round((p.size_bytes||0)/1024))+"KB"}</span></h3>
      <button class="plugin-foot-btn" onclick="openPluginReadme('${esc(p.dir)}','${esc(p.name||p.dir)}')"><svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><path d="M14 2v6h6"/><path d="M16 13H8"/><path d="M16 17H8"/></svg>说明</button></div>
      <p class="plugin-desc">${esc(p.description||"")}</p>
      ${meta?`<p class="plugin-meta">${esc(meta)}</p>`:""}
      <div class="plugin-foot">
        ${(p.config&&p.config.length)?`<button class="plugin-foot-btn" onclick="openPluginConfig('${esc(p.dir)}')">
          <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>
          配置</button>`:""}
        <button class="plugin-foot-btn plugin-del" onclick="deletePlugin('${esc(p.dir)}','${esc(p.name||p.dir)}')"><svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"/><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/></svg>删除</button>
        <label class="switch"><input type="checkbox" ${p.enabled?"checked":""}
          onchange="togglePlugin('${esc(p.dir)}',this.checked)"><span class="slider"></span></label>
      </div>
    </div>`;
  }).join("")+"</div>";
}
async function togglePlugin(dir,en){
  const r=await post("/api/plugins/toggle",{dir:dir,enabled:en});
  toast(r.ok?(en?"插件已启用":"插件已禁用"):(r.error||"操作失败")); loadPlugins();
}

let pluginCfgDir="", pluginCfgFields=[];
async function openPluginConfig(dir){
  const list=await j("/api/plugins");
  const p=(list.plugins||[]).find(x=>x.dir===dir); if(!p) return;
  pluginCfgDir=dir; pluginCfgFields=p.config||[];
  const cur=await j("/api/plugins/config?dir="+encodeURIComponent(dir));
  const vals=cur.config||{};
  document.getElementById("pluginModalTitle").textContent=(p.name||dir)+" 配置";
  document.getElementById("pluginModalFields").innerHTML=pluginCfgFields.map(f=>{
    if(f.type==="bool") return `<label class="cfg-label cfg-bool">${esc(f.label||f.key)}
      <span class="switch"><input type="checkbox" id="cfg-${esc(f.key)}"
        ${vals[f.key]!=="false"?"checked":""}><span class="slider"></span></span></label>`;
    if(f.type==="textarea") return `<label class="cfg-label">${esc(f.label||f.key)}${f.required?" *":""}
      <textarea class="cfg-input" id="cfg-${esc(f.key)}" rows="5"
        placeholder="${esc(f.placeholder||"")}">${esc(vals[f.key]||"")}</textarea></label>`;
    return `<label class="cfg-label">${esc(f.label||f.key)}${f.required?" *":""}
     <input class="cfg-input" id="cfg-${esc(f.key)}" type="${f.type==="password"?"password":"text"}"
       value="${esc(vals[f.key]||"")}"></label>`;}).join("");
  const actions=document.querySelector("#pluginModal .modal-actions");
  actions.style.display="flex";
  actions.innerHTML='<button class="gray" onclick="closePluginConfig()">取消</button>'+
    '<button class="btn" onclick="savePluginConfig()">保存</button>';
  document.getElementById("pluginModal").style.display="flex";
}
function closePluginConfig(){
  document.getElementById("pluginModal").style.display="none";
  document.querySelector("#pluginModal .modal-box").classList.remove("wide");
}
async function savePluginConfig(){
  const config={};
  for(const f of pluginCfgFields){const el=document.getElementById("cfg-"+f.key);
    config[f.key]=f.type==="bool"?(el.checked?"true":"false"):el.value;}
  const r=await post("/api/plugins/config",{dir:pluginCfgDir,config:config});
  toast(r.ok?"配置已保存":"保存失败"); if(r.ok) closePluginConfig();
}

let pluginDelDir="";
function deletePlugin(dir,name){
  pluginDelDir=dir;
  document.getElementById("pluginModalTitle").textContent="删除插件";
  document.getElementById("pluginModalFields").innerHTML=
    '<p class="hint">确定删除插件「'+esc(name)+'」？目录和配置都会删掉。</p>';
  const actions=document.querySelector("#pluginModal .modal-actions");
  actions.style.display="flex";
  actions.innerHTML='<button class="gray" onclick="closePluginConfig()">取消</button>'+
    '<button class="btn danger" onclick="confirmDeletePlugin()">删除</button>';
  document.getElementById("pluginModal").style.display="flex";
}
async function confirmDeletePlugin(){
  const r=await post("/api/plugins/delete",{dir:pluginDelDir});
  closePluginConfig();
  toast(r.ok?"插件已删除":"删除失败"); loadPlugins();
}
async function openPluginReadme(dir,name){
  const r=await j("/api/plugins/readme?dir="+encodeURIComponent(dir));
  document.getElementById("pluginModalTitle").textContent=name+" 使用说明";
  document.getElementById("pluginModalFields").innerHTML=
    '<pre class="plugin-readme">'+esc(r.readme||"暂无说明")+"</pre>";
  document.querySelector("#pluginModal .modal-actions").style.display="none";
  document.getElementById("pluginModal").style.display="flex";
}

async function openAvailablePlugins(){
  document.getElementById("pluginModalTitle").textContent="添加插件";
  document.getElementById("pluginModalFields").innerHTML='<p class="hint">加载中…</p>';
  document.querySelector("#pluginModal .modal-actions").style.display="none";
  document.querySelector("#pluginModal .modal-box").classList.add("wide");
  document.getElementById("pluginModal").style.display="flex";
  const r=await j("/api/plugins/available");
  if(!r.ok){
    document.getElementById("pluginModalFields").innerHTML=
      '<p class="hint">拉取失败：'+esc(r.error||"")+"</p>"; return;
  }
  document.getElementById("pluginModalFields").innerHTML=
    (r.plugins||[]).map(p=>`<div class="avail-row">
      <div><b>${esc(p.name||p.dir)}</b>
      <p class="hint">${esc(p.description||"")}</p></div>
      <button class="btn" ${p.installed?"disabled":""}
        onclick="installPlugin('${esc(p.dir)}')">${p.installed?"已安装":"安装"}</button>
    </div>`).join("") || '<p class="hint">暂无可用插件</p>';
}
async function installPlugin(dir){
  toast("安装中…");
  const r=await post("/api/plugins/install",{dir:dir});
  toast(r.ok?"安装完成":"安装失败："+(r.error||""));
  if(r.ok){ closePluginConfig(); loadPlugins(); renderPluginPages(); }
}

// 服务插件页面菜单（动态）
async function renderPluginPages(){
  const r=await j("/api/plugins");
  document.querySelectorAll(".plugin-page-nav").forEach(e=>e.remove());
  const nav=document.querySelector(".nav");
  (r.pages||[]).forEach(pg=>{
    const b=document.createElement("button");
    b.className="plugin-page-nav";
    b.innerHTML='<span class="ico">◆</span>'+esc(pg.title);
    b.onclick=()=>{
      document.querySelectorAll(".nav button").forEach(e=>e.classList.remove("active"));
      b.classList.add("active");
      document.querySelectorAll(".page").forEach(e=>e.classList.remove("active"));
      document.getElementById("page-plugin-page").classList.add("active");
      document.getElementById("pluginPageFrame").src="/plugin-page/"+pg.dir+
        "/?_theme="+(document.documentElement.dataset.theme||"dark");
    };
    nav.appendChild(b);
  });
}
renderPluginPages();

function reloadPluginFrame(){const f=document.getElementById('pluginPageFrame');if(f&&f.src&&document.getElementById('page-plugin-page').classList.contains('active')){const u=new URL(f.src);u.searchParams.set('_theme',document.documentElement.dataset.theme||'dark');f.src=u.toString();}}

// 插件页 iframe 高度自适应，滚动交给外层页面
function fitPluginFrame(){const f=document.getElementById('pluginPageFrame');try{const d=f.contentDocument;const h=Math.max(d.body?d.body.scrollHeight:0,d.body?d.body.offsetHeight:0);if(h>100&&Math.abs(h-f.offsetHeight)>2)f.style.height=h+'px';}catch(e){}}
setInterval(fitPluginFrame,800);
document.getElementById('pluginPageFrame').addEventListener('load',()=>{fitPluginFrame();setTimeout(fitPluginFrame,600);setTimeout(fitPluginFrame,1500);});
