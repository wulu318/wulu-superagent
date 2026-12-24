// Exercise the shipped script over stdio without a real desktop or account.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { randomUUID } from 'node:crypto';
import { dirname, join } from 'node:path';
import { tmpdir } from 'node:os';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';

test('Escape, handover, stale approvals, launch preview and concurrency', { timeout: 15000 }, async t => {
  const root = mkdtempSync(join(tmpdir(), 'wulu-mcp-'));
  const script = join(root, 'server.mjs');
  const helper = join(root, 'fake.mjs');
  const src = readFileSync(new URL('./computerUseMcpServer.ts', import.meta.url), 'utf8');
  writeFileSync(script, src.split('COMPUTER_USE_MCP_SERVER_SCRIPT = String.raw`')[1].split('`;')[0]);
  writeFileSync(helper, `
    export class WindowsComputerUseClient {
      calls = 0;
      async list_windows() {
        await globalThis.nodeRepl.createElicitation({meta:{tool_params:{app:'notes.exe'}}});
        this.calls++;
        if (this.calls <= 5) return [this.calls];
        return this.open ? [{app:'NOTEPAD.EXE'}] : [];
      }
      async list_apps() { throw new Error('physical Escape key'); }
      async launch_app({app}) {
        if(app==='notepad.exe') {
          if(this.open) throw new Error('Duplicate');
          this.open=true;
        } else this.calls++;
      }
      async close() {}
    }
  `);
  let answer = 'Allow';
  let count = 0;
  let supersede = false;
  const takeover = () => writeFileSync(join(root,'manual-control'), randomUUID());
  let release;
  let notify;
  const waiting = new Promise(resolve => { notify = resolve; });
  const server = createServer(async (req, res) => {
    let raw = '';
    for await (const chunk of req) raw += chunk;
    const question = JSON.parse(raw).questions[0].question;
    count++;
    if (supersede) takeover();
    if (question.includes('notes.exe') && question.includes('启动')) {
      notify();
      await new Promise(resolve => { release = resolve; });
    }
    res.end(JSON.stringify({behavior:'allow', answers: answer ? {[question]:answer} : {}}));
  });
  const client = new Client({name:'fixture', version:'1'});
  t.after(async () => {
    release?.();
    await client.close();
    server.close();
    rmSync(root, {recursive:true, force:true});
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const sdk = dirname(fileURLToPath(import.meta.resolve('@modelcontextprotocol/sdk/client/index.js')));
  await client.connect(new StdioClientTransport({command:process.execPath, args:[script], env:{
    WULU_CONTROL_PREVIEW_BIN:process.env.CONTROL_TEST_BIN || '',
    WULU_COMPUTER_USE_MCP_SDK_ROOT:join(sdk,'../../..'),
    WULU_COMPUTER_USE_ZOD_ROOT:dirname(fileURLToPath(import.meta.resolve('zod'))),
    WULU_COMPUTER_USE_CLIENT_MODULE:helper, WULU_COMPUTER_USE_EXE:helper,
    WULU_COMPUTER_USE_ASKUSER_URL:'http://127.0.0.1:'+server.address().port,
    WULU_MCP_BRIDGE_SECRET:'fixture', WULU_COMPUTER_USE_HOME:root,
  }}));
  const call = (name,args={}) => client.callTool({name, arguments:args});
  const blocked = async (name,args) => assert.equal((await call(name,args)).isError, true);
  const ok = async (name,args) => {
    const result = await call(name,args);
    assert.ok(!result.isError, result.content[0].text);
    return result.content[0].text;
  };
  answer = '';
  await blocked('list_windows');
  answer = 'Allow';
  await ok('list_windows');
  await ok('list_windows');
  assert.equal(count,2);
  await blocked('list_apps');
  await blocked('list_windows');
  assert.equal(count,2);
  answer = 'Deny';
  await blocked('resume_control');
  await blocked('list_windows');
  answer = 'Allow';
  await ok('resume_control');
  await ok('list_windows');
  assert.equal(count,5);
  await blocked('launch_app',{app:'cmd.exe'});
  assert.equal(count,5);
  const launching = ok('launch_app',{app:'notes.exe'});
  await waiting;
  await blocked('list_windows');
  release();
  await launching;
  assert.deepEqual(JSON.parse(await ok('list_windows')), [5]);
  if (process.env.CONTROL_TEST_BIN) {
    answer = 'Deny';
    await blocked('ensure_notepad_window');
    answer = 'Allow';
    const first = JSON.parse(await ok('ensure_notepad_window'));
    assert.equal(first.phase, 'done');
    assert.equal(first.attempted, true);
    const existing = JSON.parse(await ok('ensure_notepad_window'));
    assert.equal(existing.attempted, false);
    assert.equal(existing.progress, 3);
    assert.equal(count,8);
  }
  takeover();
  await blocked('list_windows');
  supersede = true;
  await blocked('resume_control');
  await blocked('list_windows');
  supersede = false;
  await ok('resume_control');
  const before = count;
  await ok('list_windows');
  assert.equal(count,before+1);
  writeFileSync(join(root,'manual-control'),'invalid');
  await blocked('list_windows');
});
