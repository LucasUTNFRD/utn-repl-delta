const form = document.querySelector('[data-draft-form]');
const textarea = form.elements.source;
const version = form.elements.version;
const mount = form.querySelector('[data-editor-mount]');
const toggle = form.querySelector('[data-editor-toggle]');
const status = form.querySelector('[data-draft-status]');
const save = form.querySelector('button[type="submit"]');
let savedSource = textarea.value;
let editor;
let saving = false;
let stale = status.textContent.trim() !== '';

function showEditedStatus() {
  if (saving || stale) return;
  status.textContent = textarea.value === savedSource ? 'Draft is up to date.' : 'Unsaved changes.';
}

async function showCodeMirror(moveFocus) {
  toggle.disabled = true;
  try {
    const { mountEditor } = await import('./editor.js');
    const shouldFocus = moveFocus || document.activeElement === textarea;
    mount.hidden = false;
    editor = mountEditor(mount, textarea, showEditedStatus);
    textarea.hidden = true;
    toggle.textContent = 'Use plain text editor';
    if (shouldFocus) editor.focus();
  } catch {
    mount.hidden = true;
    toggle.textContent = 'Use code editor';
    status.textContent = 'The code editor did not load. You can edit and save in the plain text editor.';
  } finally {
    toggle.disabled = false;
  }
}

function showPlainText() {
  const { anchor, head } = editor.state.selection.main;
  editor.destroy();
  editor = undefined;
  mount.hidden = true;
  textarea.hidden = false;
  textarea.focus();
  textarea.setSelectionRange(Math.min(anchor, head), Math.max(anchor, head), anchor > head ? 'backward' : 'forward');
  toggle.textContent = 'Use code editor';
}

async function saveDraft(event) {
  event.preventDefault();
  if (saving || stale) return;
  const snapshot = textarea.value;
  const body = new URLSearchParams(new FormData(form));
  saving = true;
  save.setAttribute('aria-disabled', 'true');
  status.textContent = 'Saving draft…';
  try {
    const response = await fetch(form.action, {
      method: 'POST',
      headers: { Accept: 'application/json' },
      redirect: 'error',
      body,
    });
    if (response.status === 409) {
      stale = true;
      status.textContent = 'A newer draft was saved. Your edits are still here. Open the exercise separately to compare the drafts.';
      return;
    }
    if (response.status === 401 || response.status === 403) {
      status.textContent = 'This session cannot save. Copy your edits, then reopen the activity from Moodle.';
      return;
    }
    if (response.status === 413 || response.status === 422) {
      status.textContent = 'The server rejected this source. Your edits are still here.';
      return;
    }
    if (!response.ok) throw new Error('Draft save failed');
    const result = await response.json();
    if (typeof result.version !== 'string' || !/^[1-9][0-9]*$/.test(result.version)) {
      throw new Error('Missing draft version');
    }
    version.value = result.version;
    savedSource = snapshot;
    status.textContent = textarea.value === savedSource ? 'Draft saved.' : 'Draft saved. You have newer unsaved changes.';
  } catch {
    status.textContent = 'Could not confirm the save. Your edits are still here. Try saving again.';
  } finally {
    saving = false;
    if (!stale) save.removeAttribute('aria-disabled');
  }
}

if (stale) save.setAttribute('aria-disabled', 'true');
textarea.addEventListener('input', showEditedStatus);
form.addEventListener('submit', saveDraft);
document.addEventListener('keydown', event => {
  if ((event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey && !event.isComposing &&
      event.key.toLowerCase() === 's') {
    event.preventDefault();
    form.requestSubmit();
  }
});

form.querySelector('[data-editor-shortcut]').hidden = false;
toggle.hidden = false;
toggle.addEventListener('click', () => {
  if (editor) showPlainText();
  else showCodeMirror(true);
});
if (new URLSearchParams(location.search).get('editor') === 'plain') {
  toggle.textContent = 'Use code editor';
} else {
  showCodeMirror(false);
}
