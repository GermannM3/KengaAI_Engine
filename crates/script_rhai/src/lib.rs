use engine_core::Scene;
use rhai::{Engine, AST, Dynamic, EvalAltResult, Scope};
use std::collections::HashMap;
use std::path::Path;

pub struct ScriptEngine {
    pub engine: Engine,
    pub scripts: HashMap<String, AST>,
    pub scope: Scope<'static>,
}

impl Default for ScriptEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl ScriptEngine {
    pub fn new() -> Self {
        let mut engine = Engine::new();
        engine.set_max_expr_depths(64, 64);

        engine.register_fn("vec3", make_vec3);
        engine.register_fn("add_vec3", add_vec3);
        engine.register_fn("sub_vec3", sub_vec3);
        engine.register_fn("mul_vec3_scalar", mul_vec3_scalar);
        engine.register_fn("len_vec3", len_vec3);
        engine.register_fn("norm_vec3", norm_vec3);
        engine.register_fn("print_vec3", print_vec3);

        engine.register_fn("make_scene", |_: &str| Scene::load_json_str("[]"));
        engine.register_fn("save_scene_json", |scene: &mut Scene, path: &str| {
            scene.save_json(path).is_ok()
        });

        let mut scope = Scope::new();
        scope.push_constant("PI", std::f64::consts::PI);
        scope.push_constant("TAU", std::f64::consts::TAU);
        scope.push_constant("DEG_TO_RAD", std::f64::consts::PI / 180.0);
        scope.push_constant("RAD_TO_DEG", 180.0 / std::f64::consts::PI);
        scope.push("global_time", 0.0_f64);
        scope.push("delta_time", 0.0_f64);
        scope.push("frame_count", 0_i64);

        Self {
            engine,
            scripts: HashMap::new(),
            scope,
        }
    }

    pub fn load_script_file(&mut self, name: impl Into<String>, path: impl AsRef<Path>) -> Result<(), String> {
        let data = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        self.load_script_str(name, &data)
    }

    pub fn load_script_str(&mut self, name: impl Into<String>, code: &str) -> Result<(), String> {
        let ast = self.engine.compile(code).map_err(|e| e.to_string())?;
        self.scripts.insert(name.into(), ast);
        Ok(())
    }

    pub fn run_script(&mut self, name: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        let Some(ast) = self.scripts.get(name) else {
            return Err(format!("Script '{}' not found", name).into());
        };
        self.engine.run_ast_with_scope(&mut self.scope, ast)?;
        Ok(Dynamic::UNIT)
    }

    pub fn run_script_with_result(
        &mut self,
        name: &str,
    ) -> Result<Dynamic, Box<EvalAltResult>> {
        let Some(ast) = self.scripts.get(name) else {
            return Err(format!("Script '{}' not found", name).into());
        };
        self.engine.eval_ast_with_scope(&mut self.scope, ast)
    }

    pub fn call_fn(
        &mut self,
        script_name: &str,
        fn_name: &str,
        args: impl IntoIterator<Item = Dynamic>,
    ) -> Result<Dynamic, Box<EvalAltResult>> {
        let Some(ast) = self.scripts.get(script_name) else {
            return Err(format!("Script '{}' not found", script_name).into());
        };
        let args_vec: Vec<Dynamic> = args.into_iter().collect();
        self.engine.call_fn(&mut self.scope, ast, fn_name, args_vec)
    }

    pub fn eval_expression(&mut self, expr: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        self.engine.eval_expression_with_scope(&mut self.scope, expr)
    }

    pub fn set_time(&mut self, global: f64, delta: f64, frame: i64) {
        self.scope.set_value("global_time", global);
        self.scope.set_value("delta_time", delta);
        self.scope.set_value("frame_count", frame);
    }

    pub fn set_variable<T: Clone + Send + Sync + 'static>(&mut self, name: &str, value: T) {
        self.scope.set_value(name, value);
    }

    pub fn get_variable<T: Clone + Send + Sync + 'static>(&self, name: &str) -> Option<T> {
        self.scope.get_value(name)
    }

    pub fn tick_callbacks(&mut self, dt: f32) {
        self.set_time(
            self.get_variable::<f64>("global_time").unwrap_or(0.0) + dt as f64,
            dt as f64,
            self.get_variable::<i64>("frame_count").unwrap_or(0) + 1,
        );
        let keys: Vec<String> = self.scripts.keys().cloned().collect();
        for name in keys {
            let _ = self.call_fn(&name, "on_update", vec![Dynamic::from(dt as f64)]);
        }
    }
}

fn make_vec3(x: f64, y: f64, z: f64) -> Vec<f64> {
    vec![x, y, z]
}

fn add_vec3(a: Vec<f64>, b: Vec<f64>) -> Vec<f64> {
    if a.len() != 3 || b.len() != 3 {
        return vec![0.0, 0.0, 0.0];
    }
    vec![a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub_vec3(a: Vec<f64>, b: Vec<f64>) -> Vec<f64> {
    if a.len() != 3 || b.len() != 3 {
        return vec![0.0, 0.0, 0.0];
    }
    vec![a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn mul_vec3_scalar(a: Vec<f64>, s: f64) -> Vec<f64> {
    if a.len() != 3 {
        return vec![0.0, 0.0, 0.0];
    }
    vec![a[0] * s, a[1] * s, a[2] * s]
}

fn len_vec3(a: Vec<f64>) -> f64 {
    if a.len() != 3 {
        return 0.0;
    }
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn norm_vec3(a: Vec<f64>) -> Vec<f64> {
    let l = len_vec3(a.clone());
    if l.abs() < 1e-10 {
        return a;
    }
    mul_vec3_scalar(a, 1.0 / l)
}

fn print_vec3(a: Vec<f64>) -> String {
    format!("[{}, {}, {}]", a[0], a[1], a[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_runs_simple_expr() {
        let mut s = ScriptEngine::new();
        s.load_script_str("test", "let x = 2 + 3; x * 2;").unwrap();
        let r = s.run_script_with_result("test").unwrap();
        assert_eq!(r.as_int().unwrap(), 10);
    }

    #[test]
    fn vec3_helpers_works() {
        let mut s = ScriptEngine::new();
        s.load_script_str("t", "let v = vec3(1,2,3); let w = vec3(4,5,6); let r = add_vec3(v, w); len_vec3(r) - sqrt(5*5 + 7*7 + 9*9);").unwrap();
        let r = s.run_script_with_result("t").unwrap();
        assert!(r.as_float().unwrap().abs() < 0.01);
    }

    #[test]
    fn math_constants_available() {
        let mut s = ScriptEngine::new();
        s.load_script_str("c", "PI > 3 && PI < 4 && TAU > 6 && TAU < 7").unwrap();
        let r = s.run_script_with_result("c").unwrap();
        assert!(r.as_bool().unwrap());
    }

    #[test]
    fn variable_set_get() {
        let mut s = ScriptEngine::new();
        s.set_variable("player_hp", 100i64);
        assert_eq!(s.get_variable::<i64>("player_hp"), Some(100));
    }
}
