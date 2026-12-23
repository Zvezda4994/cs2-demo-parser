// The only script of a report: copies a console command when its button is clicked
// and opens the part that a link points to. The buttons can appear later (the web
// app fills in the report after parsing), so this listens on the whole page.
document.addEventListener('click', async (event) => {
  const button = event.target.closest('button.goto');
  if (!button) return;
  const command = button.dataset.command;
  try {
    await navigator.clipboard.writeText(command);
    button.textContent = 'copied';
  } catch {
    button.textContent = 'could not copy';
  }
  setTimeout(() => { button.textContent = command; }, 1200);
});

function openTarget() {
  const target = location.hash && document.getElementById(location.hash.slice(1));
  if (target && target.tagName === 'DETAILS') target.open = true;
}
addEventListener('hashchange', openTarget);
openTarget();
