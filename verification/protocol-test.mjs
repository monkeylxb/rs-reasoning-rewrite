import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { fileURLToPath } from 'node:url'

const executable = process.platform === 'win32' ? 'reasoning-rewrite.exe' : 'reasoning-rewrite'
const binary = process.argv[2] || fileURLToPath(new URL(`../backend/target/debug/${executable}`, import.meta.url))
const protocolVersion = 9
const contributes = {
  management: { id: 'personal.reasoning-rewrite.management', version: 2, stages: ['management'], inputFormats: [], outputFormats: [] },
  middleware: { id: 'personal.reasoning-rewrite.middleware', version: 7, stages: ['request'], inputFormats: ['openai', 'chat_completions'], outputFormats: ['openai', 'chat_completions'] },
}
let record, reads = 0, sent = [], protocol
let child, buffered, pending, ready, sequence = 99, errors = '', incarnation
function writeFrame(header, payload = Buffer.alloc(0)) {
  const json = Buffer.from(JSON.stringify(header)), prefix = Buffer.alloc(12)
  prefix.writeUInt32BE(json.length); prefix.writeBigUInt64BE(BigInt(payload.length), 4)
  child.stdin.write(Buffer.concat([prefix, json, payload]))
}
function sendHello(handshake) {
  const data = Buffer.from(JSON.stringify(handshake))
  writeFrame({ type: 'hello', data_bytes: data.length }, data)
}
function sendCall(id, method, context, params, payload = Buffer.alloc(0)) {
  if (!(payload instanceof Buffer)) payload = Buffer.from(JSON.stringify(payload))
  const contextBytes = Buffer.from(JSON.stringify(context))
  const dataBytes = Buffer.from(JSON.stringify(params))
  writeFrame({ type: 'call', id, method, context_bytes: contextBytes.length, data_bytes: dataBytes.length }, Buffer.concat([contextBytes, dataBytes, payload]))
}
function result(id, value = {}, payload = Buffer.alloc(0)) {
  if (!(payload instanceof Buffer)) payload = Buffer.from(JSON.stringify(payload))
  const data = Buffer.from(JSON.stringify(value))
  writeFrame({ type: 'result', id, data_bytes: data.length }, Buffer.concat([data, payload]))
}
function error(id, code = 'rejected') {
  const data = Buffer.from(JSON.stringify({ code, message: 'mock rejection', send_state: 'not_sent', http_status: null }))
  writeFrame({ type: 'error', id, data_bytes: data.length }, data)
}

async function callback(meta, params, payload) {
  if (meta.method === 'host.middleware.next') {
    sent.push({ ...params, value: payload.length ? JSON.parse(payload) : undefined })
    return result(meta.id, { protocol, response: 'reply', status: 200, headers: [],
      body: { handle: 'untouched', framing: 'sse_event' } })
  }
  const data = payload.length ? JSON.parse(payload) : params
  assert.equal(data.namespace, 'reasoning-rewrite')
  assert.equal(data.key, 'config')
  if (meta.method === 'host.state.get') {
    reads++
    return result(meta.id, { record: record ?? null })
  }
  if (meta.method === 'host.state.put') {
    if ((record?.version ?? null) !== data.expected_version) return error(meta.id,'conflict')
    record = { version: (record?.version ?? 0)+1, value: data.value, schema_version: 1 }
    return result(meta.id, { version: record.version })
  }
  throw new Error(meta.method)
}
function parse() {
  while (buffered.length >= 12) {
    const m = buffered.readUInt32BE(), p = Number(buffered.readBigUInt64BE(4)), total = 12 + m + p
    if (buffered.length < total) return
    const meta = JSON.parse(buffered.subarray(12, 12 + m).toString())
    const body = buffered.subarray(12 + m, total)
    buffered = buffered.subarray(total)
    let data, payload = Buffer.alloc(0)
    if (meta.type === 'hello') {
      data = JSON.parse(body.subarray(0, meta.data_bytes).toString())
      payload = body.subarray(meta.data_bytes)
    } else if (meta.type === 'call') {
      meta.context = JSON.parse(body.subarray(0, meta.context_bytes).toString())
      data = JSON.parse(body.subarray(meta.context_bytes, meta.context_bytes + meta.data_bytes).toString())
      payload = body.subarray(meta.context_bytes + meta.data_bytes)
    } else if (meta.type === 'callback' || meta.type === 'result') {
      data = meta.data_bytes ? JSON.parse(body.subarray(0, meta.data_bytes).toString()) : undefined
      payload = body.subarray(meta.data_bytes ?? 0)
    } else if (meta.type === 'error' || (meta.type === 'end' && meta.data_bytes)) {
      data = JSON.parse(body.subarray(0, meta.data_bytes).toString())
      payload = body.subarray(meta.data_bytes)
    }
    if (meta.type === 'ready') {
      assert.equal(meta.protocol_version, protocolVersion)
      assert.equal(meta.incarnation, incarnation)
      ready.resolve()
    }
    else if (meta.type === 'callback') {
      assert.ok(pending.has(meta.parent_id))
      callback(meta, data, payload).catch(e => { ready.reject(e); for (const x of pending.values()) x.reject(e) })
    }
    else if (meta.type === 'suspend') {
      const waiter = pending.get(meta.id)
      assert.ok(waiter && !waiter.suspended)
      assert.equal(meta.epoch, ++waiter.epoch)
      waiter.suspended = true
    }
    else if (meta.type === 'resume') {
      const waiter = pending.get(meta.id)
      assert.ok(waiter?.suspended)
      assert.equal(meta.epoch, waiter.epoch)
      waiter.suspended = false
      writeFrame({ type: 'resumed', id: meta.id, epoch: meta.epoch })
    }
    else if (meta.type === 'result' || meta.type === 'error') {
      const waiter = pending.get(meta.id)
      if (waiter) { pending.delete(meta.id); meta.type === 'error' ? waiter.reject(new Error(JSON.stringify(data))) : waiter.resolve({ result: data, payload }) }
    }
  }
}
async function start() {
  buffered = Buffer.alloc(0); pending = new Map(); ready = Promise.withResolvers(); errors = ''; incarnation = `test_${Date.now()}`
  child = spawn(binary, [], { stdio: ['pipe', 'pipe', 'pipe'] })
  child.stdout.on('data', data => { buffered = Buffer.concat([buffered, data]); parse() })
  child.stderr.on('data', data => { errors += data }); child.on('error', e => ready.reject(e))
  child.on('exit', code => { if (code) { const e = new Error(`Plugin exited ${code}: ${errors}`); ready.reject(e); for (const w of pending.values()) w.reject(e) } })
  sendHello({ protocol_version: protocolVersion, artifact_sha256: 'a'.repeat(64), plugin_id: 'personal.reasoning-rewrite', instance_id: 'test_instance', generation: 1, incarnation, configuration: {}, contributes })
  await Promise.race([ready.promise, new Promise((_, reject) => setTimeout(() => reject(new Error(`Handshake timeout: ${errors}`)), 10000).unref())])
}
async function stop() { const exited = new Promise(resolve => child.once('exit', resolve)); writeFrame({ type: 'shutdown' }); child.stdin.end(); await exited }
async function call(method, params = {}, payload = Buffer.alloc(0), stage = 'management') {
  const id = sequence += 2, waiter = Promise.withResolvers(); pending.set(id, waiter)
  waiter.epoch = 0
  waiter.suspended = false
  const timeoutMs = stage === 'registration' ? 5000 : 60000
  sendCall(id, method, { request_id: params.request_id, call_id: id, instance_id: 'test_instance', generation: 1, incarnation, stage, timeout_ms: timeoutMs, resource_stream: false, resource_scope_id: `scope_${id}` }, params, payload)
  if (method === "middleware.handle") writeFrame({ type: "credit", id, bytes: 1048576, frames: 8 })
  return Promise.race([waiter.promise, new Promise((_, reject) => setTimeout(() => reject(new Error(`Call timeout ${method}: ${errors}`)), 10000).unref())])
}
async function request(path, body, query = '') {
  const reply = await call('management.handle', { method: body === undefined ? 'GET' : 'POST', path, query, content_type: body === undefined ? null : 'application/json', headers: [] }, body === undefined ? Buffer.alloc(0) : body)
  return { status: reply.result.status, value: JSON.parse(reply.payload.toString()) }
}


async function run(body, transport = 'http_json', chat = false) {
  protocol = chat ? 'chat_completions' : 'openai'
  sent = []
  const response = await call('middleware.handle', {
    request_id:'request_1', client_key_id:'key_1', account_group_ids:[], mount:'request',
    operation:'generate', protocol, transport, model:body.model,
    endpoint: chat ? '/v1/chat/completions' : '/v1/responses',
    headers:[], settings:{}, settings_sources:{}, account_relation:'unknown',
  },body,'request')
  assert.equal(response.result.body.kind,'pass_through')
  assert.equal(response.result.body.body.handle,'untouched')
  assert.equal(sent.length,1)
  return sent[0]
}

try {
  await start()
  const registration = await call('plugin.register', {}, Buffer.alloc(0), 'registration')
  assert.deepEqual(registration.result.contributes,contributes)
  const ui = JSON.parse((await call('management.register',{},Buffer.alloc(0),'registration')).payload)
  assert.equal(ui.pages[0].entry,'web/index.html')
  assert.equal(ui.routes.length,2)
  const first = await request('api/config')
  assert.equal(first.status,200)
  assert.equal(first.value.version,null)
  assert.deepEqual(first.value.config.missing, {to:'high', enabled:true})
  const missing = {model:'alias', input:'hello'}
  assert.equal((await run(missing)).value.reasoning.effort,'high')
  assert.equal((await run({...missing, reasoning:{summary:'auto'}}, 'http_sse')).value.reasoning.summary,'auto')
  assert.equal((await run({model:'alias',messages:[]},'http_json',true)).value.reasoning_effort,'high')
  assert.equal((await run({...missing,type:'response.create'},'web_socket')).value.reasoning.effort,'high')
  assert.equal((await run({...missing,type:'response.create',previous_response_id:'resp_1'},'web_socket')).body,'preserve')
  const body = { model:'alias',input:'hello',reasoning:{effort:'none'} }
  assert.equal((await run(body)).value.reasoning.effort,'high')
  const settings = { version:null, config:{scope:'selected',models:['alias'],rules:[
    {from:'none',to:'medium',enabled:true},{from:'medium',to:'high',enabled:true},{from:'',to:'low',enabled:true},
  ]}}
  const saved = await request('api/config',settings)
  assert.equal(saved.status,200)
  assert.equal(saved.value.version,1)
  assert.deepEqual(saved.value.config.missing,{to:'high',enabled:true})
  assert.equal((await run(body)).value.reasoning.effort,'medium')
  assert.equal((await run({...missing,model:'other'})).body,'preserve')
  assert.equal((await run(body,'http_sse')).value.reasoning.effort,'medium')
  assert.equal((await run({...body,model:'other'})).body,'preserve')
  assert.equal((await run({model:'alias',messages:[],reasoning_effort:null},'http_json',true)).value.reasoning_effort,'low')
  assert.equal((await run({...body,type:'response.create'},'web_socket')).value.reasoning.effort,'medium')
  const readsAfterSave = reads
  assert.ok(readsAfterSave > 1)
  assert.equal((await run(body)).value.reasoning.effort,'medium')
  assert.equal(reads, readsAfterSave + 1)
  assert.equal((await request('api/config',settings)).status,409)
  assert.equal((await request('api/config',{version:1, config:{...settings.config,rules:[...settings.config.rules,...settings.config.rules]}})).status,400)
  assert.equal((await run(body)).value.reasoning.effort,'medium')
  record = { version: 2, schema_version: 1, value: { ...settings.config, missing: { to:'high', enabled:true }, rules: [
    {from:'none',to:'low',enabled:true},{from:'medium',to:'high',enabled:true},{from:'',to:'low',enabled:true},
  ]}}
  assert.equal((await run(body)).value.reasoning.effort,'low')
  assert.equal((await request('api/config')).value.version, 2)
  await stop()
  await start()
  assert.equal((await run(body)).value.reasoning.effort,'low')
  assert.equal((await request('api/config')).value.version, 2)
  const disabled = await request('api/config',{version:2,config:{...settings.config,missing:null}})
  assert.equal(disabled.status,200)
  await stop()
  await start()
  assert.equal((await run(missing)).body,'preserve')
  assert.equal((await run(body)).value.reasoning.effort,'medium')
  console.log('PASS RPC v9 · registration, versioned cache, external reload, CAS, restart, HTTP/SSE/WS, Chat, bypass')
  if (process.argv.includes('--bench')) {
    for (const size of [4096, 65536, 262144, 1048576]) {
      const input = 'a'.repeat(size - Buffer.byteLength(JSON.stringify({...body, input:''})))
      const sample = {...body, input}
      const times = []
      for (let i = 0; i < 110; i++) {
        const start = performance.now()
        const result = await run(sample)
        const elapsed = performance.now()-start
        assert.equal(result.value.reasoning.effort, 'medium')
        if (i >= 10) times.push(elapsed)
      }
      times.sort((a,b)=>a-b)
      console.log(size/1024, 'KiB · p50', times[49].toFixed(2), 'ms · p95', times[94].toFixed(2), 'ms')
    }
  }
  await stop()
} finally { child?.kill() }
