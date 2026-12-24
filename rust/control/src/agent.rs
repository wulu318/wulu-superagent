//! Model output is data. Only the host can submit a goal, pause or cancel.
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Arc, Condvar, Mutex};
use wasmi::{Config, Engine, Linker, Module, Store, StoreLimitsBuilder};
pub type Result<T> = std::result::Result<T, &'static str>;
#[derive(Default, Clone)]
pub struct Gate(Arc<(Mutex<(bool, bool)>, Condvar)>);
impl Gate {
    pub fn pause(&self, on: bool) {
        self.0 .0.lock().unwrap().0 = on;
        self.0 .1.notify_all()
    }
    pub fn cancel(&self) {
        self.0 .0.lock().unwrap().1 = true;
        self.0 .1.notify_all()
    }
    pub fn check(&self) -> Result<()> {
        let (state, cv) = &*self.0;
        let s = cv
            .wait_while(state.lock().unwrap(), |s| s.0 && !s.1)
            .unwrap();
        if s.1 {
            Err("已接管，未继续执行")
        } else {
            Ok(())
        }
    }
}
// Three immutable binary modules built from the equivalent WAT in tests.
// No WASI, environment, host functions, clock, network, files, threads or subprocesses.
fn compute(module: &[u8], a: i64, b: i64) -> Option<i64> {
    if module.len() > 4096 {
        return None;
    }
    let mut cfg = Config::default();
    cfg.consume_fuel(true);
    let engine = Engine::new(&cfg);
    let module = Module::new(&engine, module).ok()?;
    if module.imports().len() != 0 {
        return None;
    }
    let limits = StoreLimitsBuilder::new()
        .instances(1)
        .tables(0)
        .memories(0)
        .memory_size(0)
        .trap_on_grow_failure(true)
        .build();
    let mut store = Store::new(&engine, limits);
    store.limiter(|l| l);
    store.set_fuel(5000).ok()?;
    let inst = Linker::new(&engine)
        .instantiate(&mut store, &module)
        .ok()?
        .ensure_no_start(&mut store)
        .ok()?;
    inst.get_typed_func::<(i64, i64), i64>(&store, "run")
        .ok()?
        .call(&mut store, (a, b))
        .ok()
}
fn binary(op: u8) -> Vec<u8> {
    let mut m=b"\0asm\x01\0\0\0\x01\x07\x01\x60\x02\x7e\x7e\x01\x7e\x03\x02\x01\0\x07\x07\x01\x03run\0\0\x0a\x09\x01\x07\0\x20\0\x20\x01".to_vec();
    m.extend([op, 11]);
    m
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    op: String,
    a: i32,
    b: i32,
}
impl Step {
    fn run(&self) -> Result<i64> {
        let (a, b) = (i64::from(self.a), i64::from(self.b));
        let (opcode, expected) = match self.op.as_str() {
            "add" => (124, a + b),
            "sub" => (125, a - b),
            "mul" => (126, a * b),
            _ => return Err("未授权工具"),
        };
        let value = compute(&binary(opcode), a, b).ok_or("工具隔离执行失败")?;
        if value != expected {
            return Err("结果核对失败");
        }
        Ok(value)
    }
}
/// Explicitly local, bounded grammar. No part of the expression is sent to a provider.
pub fn local(expression: &str, gate: &Gate, mut progress: impl FnMut(String)) -> Result<String> {
    let s = expression.trim();
    let bad = "示例 12 × 8 + 6，最多 6 步，仅支持整数加减乘";
    if s.len() > 160 {
        return Err(bad);
    }
    let mut values = vec![];
    let mut ops = vec![];
    let mut rest = s;
    loop {
        let n = rest.bytes().take_while(u8::is_ascii_digit).count();
        let v = rest[..n].parse::<i32>().map_err(|_| bad)?;
        values.push(v);
        rest = rest[n..].trim_start();
        if rest.is_empty() {
            break;
        }
        let op = rest.chars().next().ok_or(bad)?;
        ops.push(match op {
            '+' => "add",
            '-' => "sub",
            '*' | '×' => "mul",
            _ => return Err(bad),
        });
        if ops.len() > 6 {
            return Err(bad);
        }
        rest = rest[op.len_utf8()..].trim_start();
    }
    if ops.is_empty() {
        return Err(bad);
    }
    let mut lines = vec![];
    let total = ops.len();
    progress(format!("本机计划 · {total} 步，先乘后加减"));
    for i in 1..=total {
        gate.check()?;
        let pos = ops.iter().position(|o| *o == "mul").unwrap_or(0);
        let op = ops.remove(pos);
        let (a, b) = (values[pos], values.remove(pos + 1));
        let result = Step {
            op: op.into(),
            a,
            b,
        }
        .run()?;
        let symbol = match op {
            "add" => "+",
            "mul" => "×",
            _ => "−",
        };
        lines.push(format!(
            "{i} / {total}    {a} {symbol} {b} = {result}    已核对"
        ));
        progress(format!("本机计算 · 已核对 {i} / {total}"));
        if !ops.is_empty() {
            values[pos] = i32::try_from(result).map_err(|_| "中间值超过 32 位范围")?
        }
    }
    Ok(lines.join("\r\n"))
}

pub fn models(resp: &Value) -> Result<Vec<String>> {
    if resp["code"] != 0 {
        return Err("目录无效");
    }
    let mut ids = vec![];
    for entry in resp["data"].as_array().ok_or("目录不可用")? {
        if !entry["apiFormat"].is_null() && entry["apiFormat"] != "openai" {
            continue;
        }
        if let Some(id) = entry["modelId"].as_str().filter(|s| {
            !s.is_empty()
                && s.len() <= 128
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-./:".contains(&b))
        }) {
            if !ids.iter().any(|v| v == id) {
                ids.push(id.to_owned())
            }
        }
    }
    if ids.is_empty() {
        return Err("暂无已授权的兼容模型");
    }
    Ok(ids)
}
pub trait Provider {
    fn catalog(&mut self) -> Result<Value>;
    fn complete(&mut self, body: &Value) -> Result<Value>;
}
pub fn chat(
    p: &mut impl Provider,
    model: &str,
    history: &[(String, String)],
    goal: &str,
    gate: &Gate,
    mut progress: impl FnMut(String),
) -> Result<String> {
    if goal.trim().is_empty() || goal.len() > 12000 {
        return Err("请缩短或填写消息");
    }
    let mut messages = vec![
        json!({"role":"system","content":"你是伍陆助手。复杂任务先给简短计划，按需使用允许的工具，根据实际结果回答。没有文件、联网浏览、凭据或电脑操作权限。不可声称执行了不可用操作。"}),
    ];
    for (q, a) in history.iter().skip(history.len().saturating_sub(6)) {
        messages.push(json!({"role":"user","content":q}));
        messages.push(json!({"role":"assistant","content":a}));
    }
    messages.push(json!({"role":"user","content":goal}));
    let mut count = 0;
    for round in 1..=4 {
        gate.check()?;
        progress(format!("第 {round} 轮 · 核对在线模型权限"));
        if !models(&p.catalog()?)?.iter().any(|id| id == model) {
            return Err("模型已不可用，请重新刷新");
        }
        let mut request = json!({"messages":messages,"model":model,"stream":false});
        if round < 4 {
            request["tools"] = json!([{"type":"function","function":{"name":"calculate","description":"One signed 32-bit integer operation","parameters":{"type":"object","properties":{"op":{"type":"string","enum":["add","sub","mul"]},"a":{"type":"integer"},"b":{"type":"integer"}},"required":["op","a","b"],"additionalProperties":false}}}])
        }
        if request.to_string().len() > 128 * 1024 {
            return Err("对话过长，请新建对话");
        }
        gate.check()?;
        progress(format!("第 {round} 轮 · 等待回复"));
        let response = p.complete(&request)?;
        gate.check()?;
        let choice = &response["choices"][0];
        let reply = &choice["message"];
        if reply["role"] != "assistant" || !reply["function_call"].is_null() {
            return Err("拒绝未知回复格式");
        }
        let content = reply["content"].as_str().unwrap_or_default();
        if content.contains('\0') || content.len() > 24000 {
            return Err("回复过长或格式错误");
        }
        if reply["tool_calls"].is_null() {
            if choice["finish_reason"] != "stop" || content.trim().is_empty() {
                return Err("回复不完整");
            }
            return Ok(content.into());
        }
        let calls = reply["tool_calls"].as_array().ok_or("工具格式错误")?;
        if round == 4
            || calls.is_empty()
            || calls.len() > 6 - count
            || choice["finish_reason"] != "tool_calls"
        {
            return Err("工具调用超出限制");
        }
        let mut actions = vec![];
        for call in calls {
            let id = call["id"].as_str().ok_or("缺少动作编号")?;
            if id.is_empty()
                || id.len() > 128
                || actions.iter().any(|(k, _)| *k == id)
                || call["type"] != "function"
                || call["function"]["name"] != "calculate"
            {
                return Err("拒绝未授权工具或重复编号");
            }
            let step: Step =
                serde_json::from_str(call["function"]["arguments"].as_str().ok_or("缺少参数")?)
                    .map_err(|_| "拒绝未知参数")?;
            if !matches!(step.op.as_str(), "add" | "sub" | "mul") {
                return Err("未授权工具");
            }
            actions.push((id, step));
        }
        progress(format!("第 {round} 轮 · 计划核对 {} 步计算", actions.len()));
        messages.push(json!({"role":"assistant","content":content,"tool_calls":calls}));
        for (id, step) in actions {
            gate.check()?;
            let result = step.run()?;
            count += 1;
            progress(format!("步骤 {count} · {} 已独立核对", step.op));
            messages.push(json!({"role":"tool","tool_call_id":id,"content":result.to_string()}));
        }
    }
    Err("任务达到轮次限制")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_plan() {
        let g = Gate::default();
        let s = local("12 + 7 × 6 - 5", &g, |_| {}).unwrap();
        assert!(s.ends_with("49    已核对"));
        for v in [
            "2/0",
            "1+2;exit",
            "1+2+3+4+5+6+7+8",
            "2 2",
            "99999999*99999999+1",
        ] {
            assert!(local(v, &g, |_| {}).is_err())
        }
        g.cancel();
        assert!(local("2*2", &g, |_| {}).is_err());
    }
    #[test]
    fn bounded() {
        for (op, code, v) in [("add", 124, 7), ("sub", 125, 3), ("mul", 126, 10)] {
            let wat=format!("(module (func (export \"run\") (param i64 i64)(result i64) local.get 0 local.get 1 i64.{op}))");
            assert_eq!(wat::parse_str(wat).unwrap(), binary(code));
            assert_eq!(compute(&binary(code), 5, 2), Some(v))
        }
        for body in [
            "(import \"wasi_snapshot_preview1\" \"path_open\" (func))",
            "(import \"host\" \"net\" (func))",
            "(import \"host\" \"exec\" (func))",
            "(memory 1)",
            "(func $start)(start $start)",
        ] {
            let m = wat::parse_str(format!(
                "(module {body} (func (export \"run\")(param i64 i64)(result i64) i64.const 1))"
            ))
            .unwrap();
            assert_eq!(compute(&m, 0, 0), None);
        }
        let m = wat::parse_str(
            "(module (func (export \"run\")(param i64 i64)(result i64)(loop br 0) unreachable))",
        )
        .unwrap();
        assert_eq!(compute(&m, 0, 0), None)
    }
    struct Mock(usize, bool);
    impl Provider for Mock {
        fn catalog(&mut self) -> Result<Value> {
            Ok(json!({"code":0,"data":[{"modelId":if self.1&&self.0>0{"other"}else{"m"}}]}))
        }
        fn complete(&mut self, b: &Value) -> Result<Value> {
            self.0 += 1;
            if self.0 == 1 {
                return Ok(
                    json!({"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","tool_calls":[{"id":"a","type":"function","function":{"name":"calculate","arguments":r#"{"op":"mul","a":6,"b":7}"#}}]}}]}),
                );
            }
            assert_eq!(
                b["messages"].as_array().unwrap().last().unwrap()["content"],
                "42"
            );
            Ok(
                json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"42"}}]}),
            )
        }
    }
    #[test]
    fn tool_feedback() {
        assert_eq!(
            chat(
                &mut Mock(0, false),
                "m",
                &[],
                "6*7",
                &Gate::default(),
                |_| {}
            ),
            Ok("42".into())
        )
    }
    #[test]
    fn revoke_before_next_turn() {
        let mut p = Mock(0, true);
        assert!(chat(&mut p, "m", &[], "6*7", &Gate::default(), |_| {}).is_err());
        assert_eq!(p.0, 1)
    }
    #[test]
    fn cancel_while_paused() {
        let g = Gate::default();
        g.pause(true);
        let c = g.clone();
        let t = std::thread::spawn(move || c.check());
        g.cancel();
        assert!(t.join().unwrap().is_err())
    }
    #[test]
    fn deny_extras() {
        assert!(serde_json::from_str::<Step>(r#"{"op":"add","a":1,"b":2,"path":"x"}"#).is_err());
        assert!(models(&json!({"code":0,"data":[{"modelId":"bad\nname"}]})).is_err())
    }
}
