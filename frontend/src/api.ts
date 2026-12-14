type Target = { to: string; enabled: boolean }
export type Rule = Target & { from: string | null }
export type Config = { scope: 'all' | 'selected'; models: string[]; rules: (Target & { from: string })[]; missing: Target | null }
export type Snapshot = { version: number | null; config: Config }

declare global {
  interface Window {
    codexProxyPlugin?: {
      version: number
      theme: 'light' | 'dark'
      request(options: { method: string; path: string; contentType?: string; body?: string }):
        Promise<{ status: number; contentType: string; body: ArrayBuffer }>
    }
  }
}

export const preview = import.meta.env.DEV && !window.codexProxyPlugin

export async function settings(input?: Snapshot): Promise<Snapshot> {
  if (preview) {
    const key = 'reasoning-rewrite-preview-v2'
    if (input) sessionStorage.setItem(key, JSON.stringify(input))
    const saved = sessionStorage.getItem(key)
    return saved ? JSON.parse(saved) : {
      version: null,
      config: { scope: 'all', models: [], missing: { to: 'high', enabled: true }, rules: [
        { from: 'none', to: 'high', enabled: true },
        { from: '', to: 'high', enabled: true },
        { from: 'high', to: 'xhigh', enabled: true },
      ] },
    }
  }
  const host = window.codexProxyPlugin
  if (host?.version !== 2) throw new Error('请从 RS 插件管理打开页面')
  const response = await host.request({
    path: 'api/config',
    ...(input ? { method: 'POST', contentType: 'application/json', body: JSON.stringify(input) } : { method: 'GET' }),
  })
  const data = JSON.parse(new TextDecoder().decode(response.body))
  if (response.status !== 200) throw new Error(data.error?.message || '无法读写插件配置')
  return data
}
