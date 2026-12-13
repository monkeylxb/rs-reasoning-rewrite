import { createApp } from 'vue'
import { applyResolvedTheme, resolveTheme, DEFAULT_THEME_COLOR, DEFAULT_CUSTOM_THEME_COLOR } from '@codex-proxy/ui/theme'
import App from './App.vue'
import '@codex-proxy/ui/styles.css'
import './utilities.css'
import './style.css'

const root = document.documentElement
function theme() {
  const mode = window.codexProxyPlugin?.theme ??
    (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light')
  // 宿主内联的主题优先，独立预览使用同一组件库的默认色板
  if (!root.style.getPropertyValue('--cp-color-text')) {
    applyResolvedTheme(root, resolveTheme(mode, DEFAULT_THEME_COLOR, DEFAULT_CUSTOM_THEME_COLOR))
  }
  root.dataset.theme = mode
}
theme()
window.addEventListener('codex-proxy-themechange', theme)
createApp(App).mount('#app')
