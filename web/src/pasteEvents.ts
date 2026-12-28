/**
 * When a `paste` event last reached this page. Heard at the window before any other handler, from
 * the page's first script on: a host may hold a paste back while it reads the system clipboard
 * (the pictures of a copied text), and gives it to the editor a moment later.
 */
let last = Number.NEGATIVE_INFINITY

if (typeof window !== 'undefined') {
  window.addEventListener('paste', () => {
    last = performance.now()
  }, true)
}

/** Whether a `paste` event came at `time` (`performance.now()`) or later. */
export const pastedSince = (time: number) => last >= time
