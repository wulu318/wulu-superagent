// Whole-process latency, including startup, file I/O and JSON summary.
// The TS comparator loads only the legacy store, not the Electron application.
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

if (process.argv[2] === '--baseline') {
  const store=await import('../../../src/main/libs/memory/memoryEventStore.ts');
  const events=store.readEvents(process.argv[3]);
  const records=store.reduceEvents(events);
  process.stdout.write(JSON.stringify({stats:{...store.summarize(records),events:events.length}}));
} else {
  const exe=path.resolve(process.argv[2]);
  const root=fs.mkdtempSync(path.join(os.tmpdir(),'wulu-bench-'));
  try {
    fs.mkdirSync(path.join(root,'memory'));
    const input=path.join(root,'memory','events.jsonl');
    const digest=()=>createHash('sha256').update(fs.readFileSync(input)).digest('hex');
    for (const count of [0,10000]) {
      const rows=Array.from({length:count},(_,i)=>JSON.stringify({
        id:String(i),memoryId:'mem_'+(i%2500),type:i<2500?'add':'update',
        text:'合成记忆 '+i,tags:['demo','sample'],ts:i,source:{kind:'manual'}
      }));
      fs.writeFileSync(input,rows.join('\n'));
      const before=digest();
      const times={rust:[],node_ts:[]};
      for (let i=0;i<22;i++) {
        for(const runtime of i%2?['rust','node_ts']:['node_ts','rust']){
          const fd=fs.openSync(input,'r');
          const [cmd,...args]=runtime==='rust'?[exe]:[process.execPath,'--no-warnings',fileURLToPath(import.meta.url),'--baseline',root];
          const start=performance.now();
          const result=spawnSync(cmd,args,{stdio:[fd,'pipe','pipe'],timeout:30000,windowsHide:true});
          const ms=performance.now()-start;
          fs.closeSync(fd);
          assert.equal(result.status,0,runtime+' failed');
          const report=JSON.parse(result.stdout);
          if(runtime==='rust') assert.equal(report.complete,true);
          assert.deepEqual(report.stats,{active:Math.min(count,2500),deleted:0,events:count,quarantined:0});
          if(i>=2) times[runtime].push(ms);
        }
      }
      assert.equal(digest(),before);
      for (const [runtime,x] of Object.entries(times)){
        x.sort((a,b)=>a-b);
        const ms=q=>Number(x[Math.ceil(q*x.length)-1].toFixed(2));
        console.log(JSON.stringify({runtime,count,bytes:fs.statSync(input).size,runs:x.length,median_ms:ms(.5),p95_ms:ms(.95),unchanged:true}));
      }
    }
  } finally { fs.rmSync(root,{recursive:true,force:true}); }
}
