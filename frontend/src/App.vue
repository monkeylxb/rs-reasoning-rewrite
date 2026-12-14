<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { ArrowRight, CodeXml, Plus, Trash2 } from '@lucide/vue'
import { ZButton } from '@codex-proxy/ui/button'
import { ZCard } from '@codex-proxy/ui/card'
import { ZIconButton } from '@codex-proxy/ui/icon-button'
import { ZInput } from '@codex-proxy/ui/input'
import { ZSegmented } from '@codex-proxy/ui/segmented'
import { ZSelect } from '@codex-proxy/ui/select'
import { ZSwitch } from '@codex-proxy/ui/switch'
import { preview, settings, type Config, type Rule, type Snapshot } from './api'

const saved = ref<Snapshot>()
const scope = ref('all')
const modelList = ref('')
const models = computed(() => [...new Set(modelList.value.split(/[,，\s]+/).filter(Boolean))])
const rules = ref<Rule[]>([])
const pending = ref(false)
const error = ref('')
const message = ref('')
const editor = ref<{ index: number; side: 'from' | 'to' }>()
const custom = ref('')
const scopes = [{ value: 'all', label: '全部模型' }, { value: 'selected', label: '指定模型' }]
const standard = ['none', 'minimal', 'low', 'medium', 'high', 'xhigh', 'max']
const levels = computed(() => [...new Set([...standard, ...rules.value.flatMap(r => r.from ? [r.from, r.to] : [r.to])])])
// null 只在编辑器内表示未传字段，空字符串与自定义名称保持原意。
const draft = computed<Snapshot>(() => {
  const config: Config = {
    scope: scope.value === 'all' ? 'all' : 'selected', models: models.value, rules: [], missing: null,
  }
  for (const { from, to, enabled } of rules.value) {
    if (from === null) config.missing = { to, enabled }
    else config.rules.push({ from, to, enabled })
  }
  return { version: saved.value?.version ?? null, config }
})
function sameConfig(a: Config, b: Config) {
  return a.scope === b.scope
    && a.models.length === b.models.length && a.models.every((v, i) => v === b.models[i])
    && a.missing?.to === b.missing?.to && a.missing?.enabled === b.missing?.enabled
    && a.rules.length === b.rules.length && a.rules.every((v, i) => {
      const other = b.rules[i]
      return v.from === other.from && v.to === other.to && v.enabled === other.enabled
    })
}
const dirty = computed(() => saved.value && !sameConfig(saved.value.config, draft.value.config))
const invalid = computed(() => scope.value === 'selected' && !models.value.length ? '请填写模型 ID' : '')
watch(draft, () => { message.value = '' }, { deep: true, flush: 'sync' })

function reset() {
  if (!saved.value) return
  const config = saved.value.config
  scope.value = config.scope
  modelList.value = config.models.join(', ')
  rules.value = config.rules.map(rule => ({ ...rule }))
  if (config.missing) rules.value.push({ from: null, ...config.missing })
  editor.value = undefined
  error.value = message.value = ''
}
async function sync(save = false) {
  if (pending.value) return
  pending.value = true
  error.value = message.value = ''
  try {
    saved.value = await settings(save ? draft.value : undefined)
    reset()
    if (save) message.value = preview ? '已保存到本次预览' : '设置已保存'
  } catch (e) {
    error.value = e instanceof Error ? e.message : '无法访问插件配置'
  } finally { pending.value = false }
}
onMounted(() => sync())

// 控件的特殊选项使用独立的值域，避免与自定义档位重名
function option(level: string | null) {
  if (level === null) return { value: 'missing', label: '未传字段' }
  return { value: 'level:' + level, label: level || '空值' }
}
function options(index: number, side: 'from' | 'to') {
  const from = side === 'from'
  const values = from ? ['none', '', null, ...levels.value.slice(1)] : levels.value
  return [
    ...values.map(v => ({
      ...option(v),
      disabled: from ? rules.value.some((r, i) => i !== index && r.from === v) : rules.value[index].from === v,
    })),
    { value: 'custom', label: '自定义…', disabled: false },
  ]
}
function openCustom(index: number, side: 'from' | 'to') {
  custom.value = ''
  editor.value = { index, side }
}
function assign(index: number, side: 'from' | 'to', value: string) {
  const rule = rules.value[index]
  if (!rule) rules.value.push({ from: value, to: value === 'high' ? 'xhigh' : 'high', enabled: true })
  else {
    rule[side] = value
    if (rule.from === rule.to) rule.to = value === 'high' ? 'medium' : 'high'
  }
  editor.value = undefined
}
function choose(index: number, side: 'from' | 'to', value?: string) {
  if (value === 'custom') openCustom(index, side)
  else if (value === 'missing' && side === 'from') rules.value[index].from = null
  else if (value?.startsWith('level:')) assign(index, side, value.slice(6))
}
function add() {
  if (!rules.value.some(r => r.from === null)) {
    rules.value.push({ from: null, to: 'high', enabled: true })
    return
  }
  const unused = ['low', 'medium', 'xhigh', 'max', 'minimal', 'none', '', ...levels.value]
    .find(v => !rules.value.some(r => r.from === v))
  if (unused === undefined) openCustom(rules.value.length, 'from')
  else assign(rules.value.length, 'from', unused)
}
const customError = computed(() => {
  const edit = editor.value, value = custom.value.trim()
  if (!edit || !value) return '请输入档位'
  if (/[\u0000-\u001f\u007f-\u009f]/.test(value)) return '档位不能包含控制字符'
  if (edit.side === 'from' && rules.value.some((r, i) => i !== edit.index && r.from === value)) return '该传入值已有规则'
  if (edit.side === 'to' && rules.value[edit.index].from === value) return '目标档位不能与传入值相同'
  return ''
})
function confirmCustom() {
  if (editor.value && !customError.value) assign(editor.value.index, editor.value.side, custom.value.trim())
}

const endpoints = ['/v1/responses', '/v1/chat/completions'].map(value => ({ value, label: value }))
const endpoint = ref(endpoints[0].value)
const sampleModel = ref('gpt-6.2-sol')
const sample = ref('level:none')
const samples = computed(() => [
  option('none'), { value: 'empty', label: '空字符串' }, { value: 'spaces', label: '纯空白' },
  { value: 'null', label: 'null' }, { value: 'missing', label: '未传字段' },
  ...levels.value.slice(1).map(option),
])
watch(samples, values => { if (!values.some(v => v.value === sample.value)) sample.value = 'level:none' })
const result = computed(() => {
  const v = sample.value
  const key = v === 'missing' ? null : v.startsWith('level:') ? v.slice(6) : ''
  const before = ({ empty: '""', spaces: '"   "', null: 'null', missing: '未传' } as Record<string, string>)[v] ?? JSON.stringify(key)
  const i = rules.value.findIndex(rule => rule.from === key)
  const rule = rules.value[i]
  const reason = !sampleModel.value.trim() ? '请填写请求模型'
    : scope.value === 'selected' && !models.value.includes(sampleModel.value.trim()) ? '模型不在范围内'
    : !rule ? '未命中规则' : !rule.enabled ? '规则已停用' : ''
  const chained = !reason && rules.value.some(r => r.enabled && r.from === rule.to)
  return { before, after: reason ? before : JSON.stringify(rule.to), match: !reason,
    text: reason || '命中第 ' + (i + 1) + ' 条',
    note: chained ? '到 ' + rule.to + ' 即停止，不再继续映射'
      : reason ? '插件保留原值，RS 仍会执行自身的兼容规则' : '每个值只匹配一次，请确认上游模型支持目标档位' }
})
const locked = computed(() => pending.value || !!editor.value)
</script>

<template>
  <main :class="{ preview }">
    <h1 v-if="preview">推理强度映射 · 本地预览</h1>
    <div v-if="error" class="bar notice" role="alert">
      <span>{{ error }}</span><ZButton :disabled="pending" @click="sync()">重新加载</ZButton>
    </div>
    <p v-if="!saved && pending">正在读取映射规则…</p>
    <template v-if="saved">
      <ZCard padding="none" class="panel">
        <div class="bar scope">
          <div><h2>模型范围</h2><p>按 RS 映射前的请求模型匹配</p></div>
          <ZSegmented v-model="scope" :options="scopes" :disabled="pending" aria-label="模型范围" />
        </div>
        <div v-if="scope === 'selected'" class="models">
          <ZInput v-model="modelList" :disabled="pending" aria-label="模型 ID" placeholder="gpt-6.2-sol, team-model" />
          <p>使用别名时填入别名，多个模型 ID 用逗号或空格分隔</p>
        </div>
        <div class="bar title">
          <h2>映射规则</h2>
          <ZButton type="primary" variant="plain" size="small" :disabled="locked" @click="add"><Plus :size="15" />添加规则</ZButton>
        </div>
        <div v-if="rules.length" class="grid labels"><span>传入值</span><span/><span>目标档位</span><span>启用</span></div>
        <p v-else>暂无规则，所有请求保持原样</p>
        <div v-for="(rule, i) in rules" :key="i" class="grid line">
          <ZSelect :model-value="option(rule.from).value" :options="options(i,'from')" :disabled="locked"
            :aria-label="'第 ' + (i+1) + ' 条传入值'" @update:model-value="choose(i,'from',$event)" />
          <ArrowRight :size="17" />
          <ZSelect :model-value="option(rule.to).value" :options="options(i,'to')" :disabled="locked"
            :aria-label="'第 ' + (i+1) + ' 条目标档位'" @update:model-value="choose(i,'to',$event)" />
          <ZSwitch v-model="rule.enabled" :disabled="locked" :aria-label="'启用第 ' + (i+1) + ' 条规则'" />
          <ZIconButton size="small" :disabled="locked" :aria-label="'删除第 ' + (i+1) + ' 条规则'" @click="rules.splice(i,1)"><Trash2 :size="16"/></ZIconButton>
        </div>
        <div v-if="editor" class="custom">
          <p>第 {{ editor.index+1 }} 条 · 自定义{{ editor.side === 'from' ? '传入值' : '目标档位' }}</p>
          <div class="bar">
            <ZInput v-model="custom" aria-label="自定义档位" placeholder="输入档位名称" @keydown.enter="confirmCustom" />
            <ZButton :disabled="!!customError" @click="confirmCustom">确定</ZButton>
            <ZButton @click="editor = undefined">取消</ZButton>
          </div>
          <p v-if="custom && customError" role="alert">{{ customError }}</p>
        </div>
        <p class="hint">空值包括空字符串、纯空白和 null。“未传字段”用于补充缺少的推理强度，原生续接和已有强度更新的请求除外。</p>
        <footer class="bar">
          <span role="status">{{ invalid || message || (dirty ? '尚未保存' : '') }}</span>
          <div class="actions"><ZButton :disabled="pending" @click="reset">重置</ZButton>
          <ZButton type="primary" :disabled="locked || !dirty || !!invalid" :loading="pending" @click="sync(true)">保存设置</ZButton></div>
        </footer>
      </ZCard>
      <ZCard padding="none" class="panel">
        <div class="bar"><h2><CodeXml :size="18" />映射预览</h2><small>模拟请求 · 单次匹配</small></div>
        <div class="samples">
          <div>接口<ZSelect v-model="endpoint" :options="endpoints" aria-label="接口" /></div>
          <div>请求模型<ZInput v-model="sampleModel" aria-label="请求模型" /></div>
          <div>传入值<ZSelect v-model="sample" :options="samples" aria-label="模拟传入值" /></div>
        </div>
        <div class="result" :class="{ matched: result.match }" aria-live="polite">
          <code>{{ endpoint === endpoints[0].value ? 'reasoning.effort' : 'reasoning_effort' }}</code>
          <code>{{ result.before }}</code><ArrowRight :size="16" /><b>{{ result.after }}</b><span>{{ result.text }}</span>
        </div>
        <p>{{ result.note }}</p>
      </ZCard>
    </template>
  </main>
</template>
