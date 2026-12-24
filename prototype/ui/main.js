const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

async function refresh() {
  const s = await invoke('view');
  $('count').textContent = s.count > 9 ? '9+' : s.count;
  $('last').textContent = s.last || 'None yet';
  if (s.confirm) {
    const verb = s.confirm.action === 'approve' ? 'Approve' : 'Reject';
    $('ask-title').textContent = `${verb}? ${s.confirm.title}`;
    $('ask-body').textContent = s.confirm.body;
    $('yes').textContent = verb;
    if (!$('ask').open) $('ask').showModal();
  } else if ($('ask').open) $('ask').close();
}

$('less').onclick = () => invoke('change_count', { by: -1 });
$('more').onclick = () => invoke('change_count', { by: 1 });
$('toast').onclick = () => invoke('test_notifications');
$('close').onclick = () => invoke('close_panel');
$('yes').onclick = () => invoke('answer', { yes: true });
$('no').onclick = () => invoke('answer', { yes: false });
$('ask').addEventListener('cancel', (e) => { e.preventDefault(); invoke('answer', { yes: false }); });
addEventListener('keydown', (e) => { if (e.key === 'Escape' && !$('ask').open) invoke('close_panel'); });
window.__TAURI__.event.listen('changed', refresh);
refresh();
