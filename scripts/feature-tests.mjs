#!/usr/bin/env node
import { execute } from "./feature-tests/process.mjs";
import { createHash,randomUUID } from "node:crypto";
import { mkdtempSync,rmSync,readFileSync,writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { verify } from "./feature-tests/contract.mjs";
import { discover,git,groups } from "./feature-tests/suites.mjs";

const digest=value=>createHash("sha256").update(value).digest("hex");
const report={nonce:randomUUID(),groups:[]};
const expected={};
const env=process.env;
const [mode,target,filter,...extra]=process.argv.slice(2);
const local=mode==="--local";
const listing=mode==="--list";
const listed={};
const file=join(tmpdir(),"feature-"+report.nonce+".json");
async function check(name,minimum){
  const start=performance.now();
  const result={name,status:"SETUP",expected:[],executed:[],passed:[],failed:[],ignored:[],skipped:[]};
  report.groups.push(result);
  const scratch=mkdtempSync(join(tmpdir(),"ft-"));
  let exit;
  const command=async(argv,allowed=[0],cwd)=>{
    const child=await execute(argv,cwd,groups[name]*1000-(performance.now()-start),scratch);
    exit=child.status;
    if(!result.exit||child.reason||!allowed.includes(exit))result.exit=exit;
    result.signal=child.signal;
    if(child.reason)result.reason=child.reason;
    if(child.reason||!allowed.includes(exit))throw Error();
    return child.stdout;
  };
  try{
    const all=await discover(name,command);
    if(listing){
      listed[name]=all.flatMap(s=>s.ids).sort();
      return;
    }
    const shards=filter?all.filter(s=>s.ids.some(id=>id.includes(filter)||digest(id).startsWith(filter))):all;
    if(!shards.length&&filter){
      result.reason="zero matches";
      throw Error();
    }
    const ids=shards.flatMap(s=>s.ids);
    result.expected=ids.map(digest);
    if(!ids.length||new Set(ids).size!==ids.length||shards.some(s=>!s.ids.length)||
       !minimum?.length||minimum.some(id=>!all.some(s=>s.ids.includes(id)))){
      result.reason="inventory";
      throw Error();
    }
    expected[name]=[...result.expected];
    for(const shard of shards){
      exit=null;
      const rows=await shard.run(command);
      for(const [id,status] of rows){
        if(!["passed","failed","ignored","skipped"].includes(status))throw Error();
        if(status==="passed"||status==="failed")result.executed.push(digest(id));
        result[status].push(digest(id));
      }
      if(!Number.isInteger(exit)||rows.some(([,status])=>status==="failed")!==(exit!==0)||
        rows.length!==shard.ids.length||new Set(rows.map(([id])=>id)).size!==rows.length||
        rows.some(([id])=>!shard.ids.includes(id)))throw Error();
    }
    if(result.skipped.length||result.ignored.length)throw Error();
    result.status=result.failed.length?"FAIL":"PASS";
  }catch(error){
    if(/^SIG[A-Z]{2,8}$/.test(error.signal))result.signal=error.signal;
    if(Number.isInteger(error.exit))result.exit=error.exit;
    throw error;
  }finally{
    rmSync(scratch,{recursive:true,force:true});
    result.durationMs=Math.ceil(performance.now()-start);
  }
}

function checkout(){
  const state=git("status","--porcelain=v2","--branch","--untracked-files=all");
  if(!state.startsWith("# branch.oid "+report.context.head+"\n# branch.head ")||/^[^#]/m.test(state)){
    report.reason="checkout";
    throw Error();
  }
  return state;
}

function binding(){
  const {workflow,run,iteration,attempt,step}=JSON.parse(env.AG_TEST_CONTEXT);
  const head=env.AG_HEAD;
  if(!/^[a-f0-9]{64}$/.test(workflow)||!/^[a-f0-9]{40}$/.test(head)||step!=="test"||
    ![run,iteration,attempt].every(n=>Number.isSafeInteger(n)&&n>0))throw Error();
  return {workflow,run,iteration,attempt,step,head};
}

try{
  if(listing){
    const names=target?target.split(","):Object.keys(groups);
    if(filter||names.some(n=>!Object.hasOwn(groups,n)))throw Error();
    for(const name of names)await check(name);
    writeFileSync(file,JSON.stringify(listed,null,2)+"\n",{mode:0o600,flag:"wx"});
    console.log(file);
    process.exit(0);
  }
  if(mode&&(!local||!target||extra.length))throw Error();
  report.context=local?{local:true,head:git("rev-parse","HEAD").trim()}:binding();
  const before=checkout();
  const contents=readFileSync("scripts/test-inventory.json");
  if(!local&&digest(contents)!==env.AG_TEST_INVENTORY)throw Error();
  const inventory=JSON.parse(contents);
  const required=local?[target]:env.AG_TEST_GROUPS.split(",");
  if(!required.every(name=>Object.hasOwn(groups,name))||new Set(required).size!==required.length)throw Error();
  for(const name of required){
    try{await check(name,inventory[name]);}
    finally{
      if(checkout()!==before){
        report.reason="checkout";
        throw Error();
      }
    }
  }
  process.exitCode=verify({context:report.context,nonce:report.nonce,expected},JSON.stringify(report));
}catch{
  process.exitCode=78;
}
writeFileSync(file,JSON.stringify(report),{mode:0o600,flag:"wx"});
if(local)console.log("LOCAL");
console.log(JSON.stringify(report.context));
if(report.reason)console.log("SETUP",report.reason);
for(const group of report.groups){
  console.log(group.status,group.name,group.passed.length+"/"+group.expected.length,group.durationMs+"ms","exit="+group.exit,"signal="+group.signal,group.reason??"",group.failed.length?"replay="+group.failed[0].slice(0,16):"");
  if(group.status!=="PASS")console.log("Rerun node scripts/feature-tests.mjs --local "+group.name);
}
console.log("Evidence "+file);
