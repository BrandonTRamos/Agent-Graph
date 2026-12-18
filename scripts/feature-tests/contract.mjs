import { isDeepStrictEqual as equal } from "node:util";

function same(ids,expected){
  return Array.isArray(ids)&&equal([...ids].sort(),[...expected].sort());
}

// Only compare with a plan owned by the caller, never one read from the report.
export function verify({context,nonce,expected},bytes){
  try{
    const report=JSON.parse(bytes);
    if(JSON.stringify(report)!==bytes||!equal(context,report.context)||!nonce||nonce!==report.nonce)return 78;
    const names=Object.keys(expected);
    if(!names.length||!same(report.groups.map(g=>g.name),names))return 78;
    let code=0;
    for(const g of report.groups){
      const ids=expected[g.name];
      if(!ids.length||new Set(ids).size!==ids.length||!same(g.expected,ids)||!same(g.executed,ids)||
        !Array.isArray(g.passed)||!Array.isArray(g.failed)||!same([...g.passed,...g.failed],ids)||
        !equal(g.ignored,[])||!equal(g.skipped,[])||!Number.isSafeInteger(g.durationMs)||g.durationMs<0||
        g.signal!==null)return 78;
      if(g.failed.length){
        if(g.status!=="FAIL"||![1,101].includes(g.exit))return 78;
        code=42;
      }else if(g.status!=="PASS"||g.exit!==0)return 78;
    }
    return code;
  }catch{
    return 78;
  }
}
