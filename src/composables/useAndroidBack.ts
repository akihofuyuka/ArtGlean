type BackHandler = () => boolean

const handlerStack: BackHandler[] = []

declare global {
  interface Window {
    __artgleanHandleBack?: () => boolean
  }
}

/**
 * Registers a LIFO Android back-gesture handler (e.g. PhotoSwipe lightbox, Sheet, Dialog).
 * Returns an unregister function.
 */
export function registerBackHandler(handler: BackHandler): () => void {
  handlerStack.push(handler)
  return () => {
    const idx = handlerStack.lastIndexOf(handler)
    if (idx >= 0) {
      handlerStack.splice(idx, 1)
    }
  }
}

/**
 * Installs `window.__artgleanHandleBack` called by Android `MainActivity`'s `OnBackPressedCallback`.
 */
export function installAndroidBackBridge(fallback: BackHandler): () => void {
  window.__artgleanHandleBack = () => {
    for (let i = handlerStack.length - 1; i >= 0; i--) {
      if (handlerStack[i]()) {
        return true
      }
    }
    return fallback()
  }

  return () => {
    delete window.__artgleanHandleBack
  }
}

/**
 * Cross-platform clipboard helper with fallback for Android WebView contexts.
 */
export async function copyTextToClipboard(text: string): Promise<boolean> {
  if (!text) return false
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text)
      return true
    }
  } catch {
    // Fall through to legacy textarea copy for Android WebView
  }
  try {
    const textarea = document.createElement('textarea')
    textarea.value = text
    textarea.setAttribute('readonly', '')
    textarea.style.position = 'fixed'
    textarea.style.opacity = '0'
    textarea.style.pointerEvents = 'none'
    document.body.appendChild(textarea)
    textarea.select()
    textarea.setSelectionRange(0, text.length)
    const ok = document.execCommand('copy')
    document.body.removeChild(textarea)
    return ok
  } catch {
    return false
  }
}
