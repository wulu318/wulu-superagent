// Run the checked-out baseline, never a JS reimplementation. Synthetic input only.
import { registerHooks } from 'node:module';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import assert from 'node:assert/strict';
import * as store from '../../../src/main/libs/memory/memoryEventStore.ts';
import * as advanced from '../../../src/main/libs/advancedMemory.ts';

registerHooks({resolve(specifier,ctx,next){
  return next(specifier === './memoryEventStore' ? './memoryEventStore.ts' : specifier,ctx);
}});
const {ensureMemoryStore}=await import('../../../src/main/libs/memory/memoryMigration.ts');
const root=fs.mkdtempSync(path.join(os.tmpdir(),'wulu-shadow-'));
const {memoryDir,events,view}=store.memoryPaths(root);
const cases=[];
function compare(name, expectedIssues=0) {
  const input=fs.readFileSync(events,'utf8');
  const log=store.readEvents(root);
  const state=store.reduceEvents(log);
  const stats={...store.summarize(state),events:log.length};
  const queries=[['',[],50],['  rust   SQL ',['DB','中文'],3],['',['db'],2]];
  const searches=queries.map(([q,tags,limit])=>store.searchMemories(state,q,{tags,limit}));
  cases.push({name,input,expectedIssues,stats,records:[...state.values()],searches});
}
try {
  fs.mkdirSync(memoryDir);
  let seq=0;
  const e=(type,memoryId,ts,extra={})=>({id:String(++seq),type,memoryId,ts,...extra});
  const lines=[
    e('update','a',9,{text:'Rust SQL',tags:['db','中文'],source:{kind:'session',sessionId:'s',deviceId:'d'}}),
    e('update','missing',1),e('add','a',2,{text:'first',source:{kind:'manual'}}),
    e('add','a',3,{text:'duplicate'}),e('promote','a',9,{targetLayer:'core'}),
    e('add','b',2,{layer:'knowledge',trust:'untrusted',text:'Rust SQL',tags:['db','中文'],source:{kind:'tool',tool:'fetch'}}),
    e('add','c',3,{layer:'diary-index',text:'日记'}),e('delete','c',6,{reason:'user-delete'}),
    e('add','d',4,{trust:'untrusted',text:'old'}),e('delete','d',5),e('purge','d',7),
    e('add','z',0),e('delete','z',0),e('promote','z',0)
  ];
  const write=()=>fs.writeFileSync(events,'\uFEFF'+lines.map(x=>JSON.stringify(x)).join('\r\n')+'\r\n\n');
  write(); compare('stable order, sources, trust and tombstones');
  lines.push(e('restore','c',10),e('restore','d',10),e('update','b',11,{trust:'trusted',source:{kind:'manual'},layer:'working'}),
      e('update','a',11,{text:'',tags:[]}));
  write(); compare('restore, irreversible purge flag and confirmation');
  fs.appendFileSync(events,'{broken\n'+JSON.stringify(e('add','tail',15))+'\n{"truncated"');
  compare('corrupt middle and tail',2);
  // Exercise the real importer and edit detection in this temp workspace only.
  fs.writeFileSync(events,'');
  fs.writeFileSync(view,'# MEMORY.md\n## 核心记忆 (Core)\n- Rust SQL ::tags:db,中文\n- 缓存 [待确认]\n');
  assert.equal(ensureMemoryStore(root).imported,2);
  assert.equal(ensureMemoryStore(root).imported,0);
  compare('legacy import');
  fs.writeFileSync(view,fs.readFileSync(view,'utf8').replace('Rust SQL','changed'));
  assert.equal(ensureMemoryStore(root).imported,1);
  compare('manual edit');
  const old=Date.now()-60*86400000;
  fs.writeFileSync(events,[e('add','retained',old,{text:'retired'}),e('delete','retained',old)].map(x=>JSON.stringify(x)).join('\n')+'\n');
  assert.equal(store.purgeTombstones(root,30),1);
  assert.equal(store.purgeTombstones(root,30),0);
  compare('real retention cutoff');
  // Deterministic mixed history.
  let seed=824;
  const rand=n=>{seed=(Math.imul(1664525,seed)+1013904223)>>>0;return seed%n;};
  lines.length=0;
  for(let i=0;i<1500;i++) lines.push(e(['add','update','delete','restore','promote','purge'][rand(6)],String(rand(47)),rand(130),
      {text:'note '+i,trust:rand(3)?'trusted':'untrusted',targetLayer:'knowledge',tags:['db']}));
  write();compare('seed 824');

  advanced.writeDiaryEntry(root,'合成日记',{date:'2025-01-02',tags:['中文']});
  advanced.writeDiaryEntry(root,'第二条',{date:'2025-01-02'});
  for (const date of ['2025-01-01','2025-01-02','2025-01-02','2025-01-03']){
    advanced.writeFutureMessage(root,date,'synthetic',{tags:['db']});
  }
  advanced.markFutureMessagesDelivered(root,'2025-01-01');
  const files={};
  for(const entry of fs.readdirSync(memoryDir,{recursive:true})){
     if(entry.endsWith('.md')) files[entry.replaceAll('\\','/')]=fs.readFileSync(path.join(memoryDir,entry),'utf8');
  }
  const date='2025-01-02';
  const diaries=advanced.listDiaryDates(root).map(d=>[d,advanced.readDiaryEntries(root,d)]);
  const pending=advanced.getPendingFutureMessages(root,date).map(m=>[m.targetDate,m.id,m.content]);
  process.stdout.write(JSON.stringify({cases,files,date,diaries,pending}));
} finally {
  fs.rmSync(root,{recursive:true,force:true});
}
