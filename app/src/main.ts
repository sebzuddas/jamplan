import { mount } from 'svelte'
import { invoke } from '@tauri-apps/api/core'
import './app.css'
import App from './App.svelte'

// Forward front-end errors to the backend log (the webview console is often not visible).
const forward = (level: 'error' | 'warn', message: string) => void invoke('frontend_log', { level, message }).catch(() => {})
window.addEventListener('error', (e) => forward('error', `${e.message} at ${e.filename}:${e.lineno}`))
window.addEventListener('unhandledrejection', (e) => forward('error', `unhandled rejection: ${String(e.reason)}`))
for (const level of ['error', 'warn'] as const) {
  const orig = console[level].bind(console)
  console[level] = (...args: unknown[]) => {
    orig(...args)
    forward(level, args.map((a) => (a instanceof Error ? `${a.name}: ${a.message}` : typeof a === 'object' ? safeJson(a) : String(a))).join(' '))
  }
}

const app = mount(App, {
  target: document.getElementById('app')!,
})

export default app

function safeJson(v: unknown) {
  try {
    return JSON.stringify(v, (_k, x) => (x instanceof Error ? `${x.name}: ${x.message}` : x)).slice(0, 500)
  } catch {
    return String(v)
  }
}
