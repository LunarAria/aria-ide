const $ = (id) => document.getElementById(id);
const NAMES = { agent: 'Agent', tasks: 'Tasks', codeHost: 'Code host', workspace: 'Workspace', terminal: 'Terminal', editor: 'Editor' };
const line = (tag, text, className) => Object.assign(document.createElement(tag), { textContent: text, className: className ?? '' });

async function api(path, options) {
  const res = await fetch(path, options);
  const body = await res.json();
  if (!res.ok) throw new Error(body.error);
  return body;
}

async function connect() {
  try {
    const status = await api('/api/status');
    $('connection').textContent = status.distro ? `Connected to WSL (${status.distro})` : 'Connected, but not running in WSL';
    for (const [slot, { plugin, error }] of Object.entries(status.slots)) {
      $('slots').append(line('dt', NAMES[slot] ?? slot),
        line('dd', error ?? plugin?.name ?? 'Empty', error ? 'bad' : plugin ? 'on' : 'empty'));
    }
    $('check').disabled = !status.slots.agent.plugin;
  } catch (e) {
    $('connection').textContent = `Can't reach the core. ${e.message}`;
  }
}

$('check').addEventListener('click', async () => {
  const button = $('check'), out = $('result');
  button.disabled = true; button.textContent = 'Asking Claude…'; out.hidden = true;
  try {
    const r = await api('/api/agent/check', { method: 'POST' });
    out.className = r.ok ? 'good' : 'bad';
    out.replaceChildren(...(r.ok
      ? [line('strong', `Claude replied: ${r.reply}`), line('p', `Plan: ${r.plan}. Model: ${r.model}.`)]
      : [line('strong', r.reason), line('code', r.fix)]));
  } catch (e) {
    out.className = 'bad'; out.replaceChildren(line('strong', e.message));
  }
  out.hidden = false; button.disabled = false; button.textContent = 'Test Claude';
});

connect();
