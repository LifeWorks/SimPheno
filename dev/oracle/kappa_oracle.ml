(* Differential-testing oracle. Protocol: see docs/rust-rewrite/ORACLE.md *)

let fbits f = `String (Printf.sprintf "%016Lx" (Int64.bits_of_float f))
(* error messages may contain partial UTF-8 bytes ("Unknown character: \xC3"):
   bytes >= 0x80 and '\\' are written as \xHH so the JSON stays UTF-8 *)
let esc_bytes s =
  let b = Buffer.create (String.length s) in
  String.iter
    (fun c ->
      if Char.code c >= 0x80 || c = '\\' then
        Buffer.add_string b (Printf.sprintf "\\x%02X" (Char.code c))
      else
        Buffer.add_char b c)
    s;
  Buffer.contents b
let to_int = Yojson.Basic.Util.to_int

let to_float j =
  match j with
  | `String s -> Int64.float_of_bits (Int64.of_string ("0x" ^ s))
  | `Int i -> float_of_int i
  | `Float f -> f
  | _ -> failwith "float expected"

let seed_of j = Array.of_list (List.map to_int (Yojson.Basic.Util.to_list j))
let field = Yojson.Basic.Util.member

let random_ops rs ops =
  List.map
    (fun op ->
      match Yojson.Basic.Util.to_list op with
      | [ `String "bits" ] -> `Int (Random.State.bits rs)
      | [ `String "int"; n ] -> `Int (Random.State.int rs (to_int n))
      | [ `String "full_int"; n ] -> `Int (Random.State.full_int rs (to_int n))
      | [ `String "int64"; n ] ->
        `String
          (Int64.to_string
             (Random.State.int64 rs
                (Int64.of_string (Yojson.Basic.Util.to_string n))))
      | [ `String "float"; x ] -> fbits (Random.State.float rs (to_float x))
      | [ `String "bool" ] -> `Bool (Random.State.bool rs)
      | _ -> failwith "unknown random op")
    ops


(* ---- Phase 3: compilation (LKappa_compiler + Eval + Model) ---- *)

(* Render a Format printer on one line (break hints become spaces): layout
   is compared in Phase 5, the content here. *)
let render_fmt (pr : Format.formatter -> unit) =
  let b = Buffer.create 64 in
  let f = Format.formatter_of_buffer b in
  Format.pp_set_margin f 1_000_000;
  Format.pp_set_max_indent f 999_999;
  pr f;
  Format.pp_print_flush f ();
  esc_bytes (Buffer.contents b)

let loc_json loc = `String (esc_bytes (Loc.to_string loc))

(* [compile] with "stop_after": the stage after which to stop *)
exception Stop_after

(* LKappa.rule_mixture_to_json is not exported: go through rule_to_json *)
let rule_mixture_to_json filenames m =
  let r =
    {
      LKappa.r_mix = m;
      r_created = [];
      r_delta_tokens = [];
      r_rate = Alg_expr.const Nbr.zero;
      r_un_rate = None;
      r_edit_style = false;
    }
  in
  match LKappa.rule_to_json ~filenames None r with
  | `Assoc l -> List.assoc "mixture" l
  | _ -> assert false

(* Pattern.cc is abstract: its 3rd field is recogn_nav *)
let cc_recogn_nav (cc : Pattern.cc) : Navigation.abstract Navigation.t = Obj.obj (Obj.field (Obj.repr cc) 2)

let compiled_compil_to_json (c : (_, _, _, _, _, _) Ast.compil) =
  let files = Array.of_list ("" :: c.Ast.filenames) in
  let filenames =
    Tools.array_fold_lefti (fun i m x -> Mods.StringMap.add x i m) Mods.StringMap.empty files
  in
  let f_mix = rule_mixture_to_json filenames in
  let f_var = JsonUtil.of_int in
  let alg = Loc.yojson_of_annoted ~filenames (Alg_expr.e_to_yojson ~filenames f_mix f_var) in
  let balg = Loc.yojson_of_annoted ~filenames (Alg_expr.bool_to_yojson ~filenames f_mix f_var) in
  let pe = Primitives.print_expr_to_yojson ~filenames f_mix f_var in
  let modif = function
    | Ast.APPLY (a, (r, pos)) ->
      `List [ `String "APPLY"; alg a; LKappa.rule_to_json ~filenames None r; Loc.yojson_of_annoted ~filenames (fun () -> `Null) ((), pos) ]
    | Ast.UPDATE (id, a) -> `List [ `String "UPDATE"; Loc.yojson_of_annoted ~filenames f_var id; alg a ]
    | Ast.STOP l -> `List (`String "STOP" :: List.map pe l)
    | Ast.SNAPSHOT (raw, l) -> `List (`String (if raw then "RAW_SNAPSHOT" else "SNAPSHOT") :: List.map pe l)
    | Ast.PRINT (file, e) -> `List [ `String "PRINT"; `List (List.map pe file); `List (List.map pe e) ]
    | Ast.PLOTENTRY -> `String "PLOTENTRY"
    | Ast.CFLOWLABEL (b, id) -> `List [ `String "CFLOWLABEL"; `Bool b; Loc.string_annoted_to_json ~filenames id ]
    | Ast.CFLOWMIX (b, m) -> `List [ `String "CFLOW"; `Bool b; Loc.yojson_of_annoted ~filenames f_mix m ]
    | Ast.DIN (k, file) -> `List [ `String "DIN"; Primitives.din_kind_to_yojson k; `List (List.map pe file) ]
    | Ast.DINOFF file -> `List (`String "DINOFF" :: List.map pe file)
    | Ast.SPECIES_OF (b, l, m) ->
      `List [ `String "SPECIES_OF"; `Bool b; `List (List.map pe l); Loc.yojson_of_annoted ~filenames f_mix m ]
  in
  (* Ast.agent_sig_to_json is not exported: reuse the parsing compil's JSON *)
  let sigs_json =
    match Ast.compil_to_json { Ast.empty_compil with Ast.filenames = c.Ast.filenames; signatures = c.Ast.signatures } with
    | `Assoc l -> List.assoc "signatures" l
    | _ -> assert false
  in
  let init_t = function
    | Ast.INIT_MIX m -> `List [ `String "mixture"; Loc.yojson_of_annoted ~filenames Raw_mixture.to_json m ]
    | Ast.INIT_TOK t -> `List [ `String "token"; `List (List.map (Loc.yojson_of_annoted ~filenames f_var) t) ]
  in
  `Assoc
    [
      "filenames", JsonUtil.of_array JsonUtil.of_string files;
      "signatures", sigs_json;
      "tokens", JsonUtil.of_list (Loc.string_annoted_to_json ~filenames) c.Ast.tokens;
      "variables", JsonUtil.of_list (JsonUtil.of_pair (Loc.string_annoted_to_json ~filenames) alg) c.Ast.variables;
      ( "rules",
        JsonUtil.of_list
          (fun (lab, guard, (r, pos)) ->
            `List
              [
                JsonUtil.of_option (Loc.string_annoted_to_json ~filenames) lab;
                LKappa.rule_to_json ~filenames guard r;
                Loc.yojson_of_annoted ~filenames (fun () -> `Null) ((), pos);
              ])
          c.Ast.rules );
      "observables", JsonUtil.of_list alg c.Ast.observables;
      ( "init",
        JsonUtil.of_list
          (fun (guard, a, i) ->
            `List
              [
                LKappa.string_guard_option_to_json ~filenames guard;
                alg a;
                init_t i;
              ])
          c.Ast.init );
      ( "perturbations",
        JsonUtil.of_list
          (Loc.yojson_of_annoted ~filenames (fun (alarm, pre, ms, post) ->
               `List
                 [
                   JsonUtil.of_option Nbr.to_yojson alarm;
                   JsonUtil.of_option balg pre;
                   `List (List.map modif ms);
                   JsonUtil.of_option balg post;
                 ]))
          c.Ast.perturbations );
      ( "configurations",
        JsonUtil.of_list
          (JsonUtil.of_pair (Loc.string_annoted_to_json ~filenames)
             (JsonUtil.of_list (Loc.string_annoted_to_json ~filenames)))
          c.Ast.configurations );
      "volumes", `List (List.map (fun (a, f, b) -> `List [ `String a; fbits f; `String b ]) c.Ast.volumes);
      ( "guard_param_values",
        Mods.StringMap.to_json JsonUtil.of_string JsonUtil.of_bool c.Ast.guard_param_values );
      ( "conflicts",
        JsonUtil.of_list
          (JsonUtil.of_triple (Loc.yojson_of_annoted ~filenames f_var) (Loc.yojson_of_annoted ~filenames f_var)
             (Loc.yojson_of_annoted ~filenames f_var))
          c.Ast.conflicts );
      ( "sequential_bonds",
        JsonUtil.of_list
          (JsonUtil.of_triple (Loc.yojson_of_annoted ~filenames f_var) (Loc.yojson_of_annoted ~filenames f_var)
             (Loc.yojson_of_annoted ~filenames f_var))
          c.Ast.sequential_bonds );
    ]

let ast_compiled_to_json (d : LKappa_compiler.ast_compiled_data) =
  let files = Array.of_list ("" :: d.LKappa_compiler.result.Ast.filenames) in
  let filenames =
    Tools.array_fold_lefti (fun i m x -> Mods.StringMap.add x i m) Mods.StringMap.empty files
  in
  `Assoc
    [
      "agents_sig", Signature.to_json d.LKappa_compiler.agents_sig;
      "contact_map", Contact_map.to_yojson d.LKappa_compiler.contact_map;
      "counters_info", Counters_info.to_yojson ~filenames d.LKappa_compiler.counters_info;
      "token_names", NamedDecls.to_json (fun () -> `Null) d.LKappa_compiler.token_names;
      "alg_vars_finder", Mods.StringMap.to_json JsonUtil.of_string JsonUtil.of_int d.LKappa_compiler.alg_vars_finder;
      "updated_alg_vars", `List (List.map (fun i -> `Int i) d.LKappa_compiler.updated_alg_vars);
      "result", compiled_compil_to_json d.LKappa_compiler.result;
    ]

(* What Model.to_yojson leaves out. Pattern.Env.t is abstract; its fields
   are (pattern.ml) sig_decl, counters_info, id_by_type, max_obs, domain,
   elementaries, single_agent_points, and a point's first field is its cc. *)
let model_extra_json ~filenames env =
  let dom = Obj.repr (Model.domain env) in
  let points : Obj.t array = Obj.obj (Obj.field dom 4) in
  let singles : (Pattern.id * Operator.DepSet.t) option array = Obj.obj (Obj.field dom 6) in
  `Assoc
    [
      ( "recogn_nav",
        `List
          (Array.to_list
             (Array.map (fun p -> Navigation.to_yojson (cc_recogn_nav (Obj.obj (Obj.field p 0)))) points)) );
      ( "single_agent_deps",
        `List
          (Array.to_list
             (Array.map (function None -> `Null | Some (_, d) -> Operator.depset_to_yojson d) singles)) );
      "counters_info", Counters_info.to_yojson ~filenames (Model.counters_info env);
    ]


(* ---- Phase 4a: runtime site graph (Edges, Matching, Roots/Instances, Counter, Expr) ---- *)

let compile_env v4 files =
  let ast =
    List.fold_left
      (fun compil file ->
        let ic = open_in_bin file in
        let lexbuf = Lexing.from_channel ic in
        lexbuf.Lexing.lex_curr_p <- { lexbuf.Lexing.lex_curr_p with Lexing.pos_fname = file };
        let compil = { compil with Ast.filenames = file :: compil.Ast.filenames } in
        let out =
          if v4 then (
            let out, err = Klexer4.model lexbuf in
            (match err with e :: _ -> raise (ExceptionDefn.Syntax_Error e) | [] -> ());
            Cst.append_to_ast_compil out compil
          ) else
            KappaParser.start_rule KappaLexer.token lexbuf compil
        in
        close_in ic;
        out)
      Ast.empty_compil files
  in
  let syntax_version = if v4 then Ast.V4 else Ast.V3 in
  let _conf = Configuration.parse ast.Ast.configurations in
  let warning ~pos:_ _ = () in
  let d = LKappa_compiler.compil_of_ast ~warning ~debug_mode:false ~syntax_version ~var_overwrite:[] ast in
  let env, _, _ =
    Eval.compile ~outputs:(fun _ -> ()) ~pause:(fun f -> f ()) ~return:(fun x -> x) ~debug_mode:false
      ~sharing:Pattern.Compatible_patterns ~compile_mode_on:false d.LKappa_compiler.agents_sig
      d.LKappa_compiler.counters_info d.LKappa_compiler.token_names d.LKappa_compiler.contact_map
      d.LKappa_compiler.result
  in
  env

let sg_exn = function
  | Invalid_argument s -> `List [ `String "Invalid_argument"; `String s ]
  | Failure s -> `List [ `String "Failure"; `String s ]
  | Assert_failure _ -> `List [ `String "Assert_failure" ]
  | Not_found -> `List [ `String "Not_found" ]
  | ExceptionDefn.Internal_Error (m, _) -> `List [ `String "Internal_Error"; `String (esc_bytes m) ]
  | ExceptionDefn.Malformed_Decl (m, _) -> `List [ `String "Malformed_Decl"; `String (esc_bytes m) ]
  | Renaming.Undefined -> `List [ `String "Undefined" ]
  | Renaming.Clashing -> `List [ `String "Clashing" ]
  | Division_by_zero -> `List [ `String "Division_by_zero" ]
  | e -> `List [ `String "exn"; `String (esc_bytes (Printexc.to_string e)) ]

let j_int_opt = function None -> `Null | Some i -> `Int i
let j_pair (a, b) = `List [ `Int a; `Int b ]
let j_agent (a, t) = j_pair (a, t)
let j_ints l = `List (List.map (fun x -> `Int x) l)
let j_coll c = j_ints (IntCollection.fold (fun x acc -> x :: acc) c [])
let j_renaming r = `List (List.map j_pair (Renaming.to_list r))
let pid (i : int) : Pattern.id = Pattern.id_of_yojson (`Int i)
let ipid (p : Pattern.id) : int = match Pattern.id_to_yojson p with `Int i -> i | _ -> assert false

(* SetMap Set shape: Node (l, v, r, h, size), pre-order (value, height) *)
let intset_shape (t : Mods.IntSet.t) =
  let rec go acc o =
    if Obj.is_int o then acc
    else (
      let v : int = Obj.obj (Obj.field o 1) in
      let h : int = Obj.obj (Obj.field o 3) in
      go (go (`List [ `Int v; `Int h ] :: acc) (Obj.field o 0)) (Obj.field o 2))
  in
  `List (List.rev (go [] (Obj.repr t)))

let j_path p =
  `List (List.map (fun ((a, s), (b, t)) -> `List [ `List [ j_agent a; `Int s ]; `List [ j_agent b; `Int t ] ]) p)

let path_of_json j =
  List.map
    (fun st ->
      match Yojson.Basic.Util.to_list st with
      | [ `List [ `List [ `Int a; `Int ta ]; `Int s ]; `List [ `List [ `Int b; `Int tb ]; `Int t ] ] ->
        ((a, ta), s), ((b, tb), t)
      | _ -> failwith "path")
    (Yojson.Basic.Util.to_list j)

let agents_of_json j =
  List.map
    (fun x -> match Yojson.Basic.Util.to_list x with [ `Int a; `Int t ] -> a, t | _ -> failwith "agent")
    (Yojson.Basic.Util.to_list j)

let j_conc_arrow = function
  | Navigation.ToNothing -> `Null
  | Navigation.ToInternal i -> `Int i
  | Navigation.ToNode (a, s) -> `List [ `Int a; `Int s ]

let j_matching ~domain ccs (m : Matching.t) =
  let (map, co) : Renaming.t Mods.IntMap.t * Mods.IntSet.t = Obj.magic m in
  `List
    [
      `List (List.map (fun (i, r) -> `List [ `Int i; j_renaming r ]) (Mods.IntMap.bindings map));
      intset_shape co;
      `List
        (Array.to_list
           (Array.map (fun l -> `List (List.map j_agent l)) (Matching.elements_with_types domain ccs m)));
    ]

let j_nbr = function
  | Nbr.I i -> `List [ `String "I"; `Int i ]
  | Nbr.I64 i -> `List [ `String "I64"; `String (Int64.to_string i) ]
  | Nbr.F f -> `List [ `String "F"; fbits f ]

let nbr_of_json j =
  match Yojson.Basic.Util.to_list j with
  | [ `String "I"; `Int i ] -> Nbr.I i
  | [ `String "I64"; `String s ] -> Nbr.I64 (Int64.of_string s)
  | [ `String "F"; f ] -> Nbr.F (to_float f)
  | _ -> failwith "nbr"

let counter_of_json j =
  let o k = field k j in
  let fo k = match o k with `Null -> None | x -> Some (to_float x) in
  let io k = match o k with `Null -> None | x -> Some (to_int x) in
  let plot_period =
    match Yojson.Basic.Util.to_list (o "plot_period") with
    | [ `String "DE"; `Int e ] -> Configuration.DE e
    | [ `String "DT"; f ] -> Configuration.DT (to_float f)
    | _ -> failwith "plot_period"
  in
  Counter.create ?init_t:(fo "init_t") ?init_e:(io "init_e") ?max_time:(fo "max_time") ?max_event:(io "max_event")
    ~plot_period ~nb_rules:(to_int (o "nb_rules")) ()

let counter_op c op =
  let fo = function `Null -> None | x -> Some (to_float x) in
  let jfo = function None -> `Null | Some f -> fbits f in
  let jinfo i =
    `List [ `Int i.Trace.Simulation_info.story_id; fbits i.Trace.Simulation_info.story_time;
            `Int i.Trace.Simulation_info.story_event ]
  in
  match op with
  | `List [ `String "advance"; dt ] -> `Bool (Counter.one_time_advance c (to_float dt))
  | `List [ `String "constructive"; `Int r ] -> `Bool (Counter.one_constructive_event ~rule_id:r c)
  | `List [ `String "clash"; `Int r ] -> `Bool (Counter.one_clashing_instance_event ~rule_id:r c)
  | `List [ `String "no_unary"; `Int r ] -> `Bool (Counter.one_no_more_unary_event ~rule_id:r c)
  | `List [ `String "no_binary"; `Int r ] -> `Bool (Counter.one_no_more_binary_event ~rule_id:r c)
  | `List [ `String "correction"; x ] ->
    `Bool (Counter.one_time_correction_event ?ti:(match x with `Null -> None | x -> Some (nbr_of_json x)) c)
  | `List [ `String "blocked" ] -> `Bool (Counter.one_blocked_event c)
  | `List [ `String "inc_stories" ] -> Counter.inc_stories c; `Null
  | `List [ `String "next_story" ] -> jinfo (Counter.next_story c)
  | `List [ `String "fill"; dt ] ->
    let l = ref [] in
    Counter.fill ~outputs:(fun c' t -> l := `List [ fbits t; fbits (Counter.current_time c') ] :: !l) c ~dt:(to_float dt);
    `List (List.rev !l)
  | `List [ `String "set_max_time"; x ] -> Counter.set_max_time c (fo x); `Null
  | `List [ `String "set_max_events"; x ] ->
    Counter.set_max_events c (match x with `Null -> None | x -> Some (to_int x)); `Null
  | `List [ `String "reinit" ] -> Counter.reinitialize c; `Null
  | `List [ `String "state" ] ->
    `List
      [ fbits (Counter.current_time c); `Int (Counter.current_event c); `Int (Counter.current_story c);
        `Int (Counter.nb_null_event c); `Int (Counter.consecutive_blocked c); jfo (Counter.time_ratio c);
        jfo (Counter.event_ratio c); j_int_opt (Counter.tracked_events c);
        `Bool (Counter.positive_plot_period c); jinfo (Counter.current_simulation_info c);
        jinfo (Counter.next_step_simulation_info c);
        `String (Counter.Efficiency.string_of_t (Counter.get_efficiency c));
        `String (Format.asprintf "%a" Counter.print_efficiency c) ]
  | `List [ `String "consecutive"; `Int r ] -> `Int (Counter.consecutive_null_event ~rule_id:r c)
  | _ -> failwith "unknown counter op"

let handle req =
  match field "cmd" req with
  | `String "random" ->
    let rs = Random.State.make (seed_of (field "seed" req)) in
    let res = random_ops rs (Yojson.Basic.Util.to_list (field "ops" req)) in
    `Assoc [ "results", `List res; "rng", `String (Lockstep.rng_fingerprint rs) ]
  | `String "random_tree" ->
    let rs = Random.State.make (seed_of (field "seed" req)) in
    let t = Random_tree.create (to_int (field "size" req)) in
    let res =
      List.map
        (fun op ->
          match Yojson.Basic.Util.to_list op with
          | [ `String "add"; i; w ] ->
            Random_tree.add (to_int i) (to_float w) t;
            `Null
          | [ `String "total" ] -> fbits (Random_tree.total t)
          | [ `String "find"; i ] -> fbits (Random_tree.find (to_int i) t)
          | [ `String "random" ] ->
            (match Random_tree.random rs t with
            | i, w -> `List [ `Int i; fbits w ]
            | exception Not_found -> `String "Not_found")
          | _ -> failwith "unknown random_tree op")
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res; "rng", `String (Lockstep.rng_fingerprint rs) ]
  | `String "intset" ->
    let rs = Random.State.make (seed_of (field "seed" req)) in
    let s = ref Mods.IntSet.empty in
    let res =
      List.map
        (fun op ->
          match Yojson.Basic.Util.to_list op with
          | [ `String "add"; i ] ->
            s := Mods.IntSet.add (to_int i) !s;
            `Null
          | [ `String "remove"; i ] ->
            s := Mods.IntSet.remove (to_int i) !s;
            `Null
          | [ `String "random" ] ->
            (match Mods.IntSet.random rs !s with
            | Some x -> `Int x
            | None -> `Null)
          | [ `String "size" ] -> `Int (Mods.IntSet.size !s)
          | [ `String "elements" ] ->
            `List (List.map (fun x -> `Int x) (Mods.IntSet.elements !s))
          | _ -> failwith "unknown intset op")
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res; "rng", `String (Lockstep.rng_fingerprint rs) ]
  | `String "intmap" ->
    (* four map slots so binary operations can be exercised *)
    let module M = Mods.IntMap in
    let m = Array.make 4 M.empty in
    (* Map.Private is not exported by setMap.mli: read the AVL node
       Node (left, key, data, right, height, size) through Obj, pre-order. *)
    let shape (t : int M.t) =
      let rec go acc o =
        if Obj.is_int o then
          acc
        else (
          let k : int = Obj.obj (Obj.field o 1) in
          let h : int = Obj.obj (Obj.field o 4) in
          go (go (`List [ `Int k; `Int h ] :: acc) (Obj.field o 0)) (Obj.field o 3)
        )
      in
      `List (List.rev (go [] (Obj.repr t)))
    in
    let opt_int = function
      | Some x -> `Int x
      | None -> `Null
    in
    let binding = function
      | Some (k, v) -> `List [ `Int k; `Int v ]
      | None -> `Null
    in
    let res =
      List.map
        (fun op ->
          match Yojson.Basic.Util.to_list op with
          | [ `String "add"; s; k; v ] ->
            let s = to_int s in
            m.(s) <- M.add (to_int k) (to_int v) m.(s);
            `Null
          | [ `String "remove"; s; k ] ->
            let s = to_int s in
            m.(s) <- M.remove (to_int k) m.(s);
            `Null
          | [ `String "pop"; s; k ] ->
            let s = to_int s in
            let o, t = M.pop (to_int k) m.(s) in
            m.(s) <- t;
            opt_int o
          | [ `String "find"; s; k ] -> opt_int (M.find_option (to_int k) m.(to_int s))
          | [ `String "mem"; s; k ] -> `Bool (M.mem (to_int k) m.(to_int s))
          | [ `String "copy"; d; s ] ->
            m.(to_int d) <- m.(to_int s);
            `Null
          | [ `String "union"; d; a; b ] ->
            m.(to_int d) <- M.union m.(to_int a) m.(to_int b);
            `Null
          | [ `String "update"; d; a; b ] ->
            m.(to_int d) <- M.update m.(to_int a) m.(to_int b);
            `Null
          | [ `String "map2"; d; a; b ] ->
            m.(to_int d) <- M.map2 (fun x y -> ((x * 10) + y) mod 997) m.(to_int a) m.(to_int b);
            `Null
          | [ `String "merge"; d; a; b ] ->
            m.(to_int d) <- M.merge m.(to_int a) m.(to_int b);
            `Null
          | [ `String "diff"; d; a; b ] ->
            let x, y = M.diff m.(to_int a) m.(to_int b) in
            m.(to_int d) <- x;
            shape y
          | [ `String "split"; s; k ] ->
            let s = to_int s in
            let (), (l, d, r) =
              M.split_with_logs (fun () () _ _ _ -> ()) () () (to_int k) m.(s)
            in
            m.(s) <- l;
            `List [ opt_int d; shape r ]
          | [ `String "filter_one"; s; md; r ] ->
            let md = to_int md and r = to_int r in
            binding (M.filter_one (fun k v -> (k + v) mod md = r) m.(to_int s))
          | [ `String "root"; s ] -> binding (M.root m.(to_int s))
          | [ `String "min_elt"; s ] -> binding (M.min_elt m.(to_int s))
          | [ `String "max_key"; s ] -> opt_int (M.max_key m.(to_int s))
          | [ `String "size"; s ] -> `Int (M.size m.(to_int s))
          | [ `String "shape"; s ] -> shape m.(to_int s)
          | [ `String "bindings"; s ] ->
            `List (List.map (fun (k, v) -> `List [ `Int k; `Int v ]) (M.bindings m.(to_int s)))
          | _ -> failwith "unknown intmap op")
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res ]
  | `String "valmap" ->
    (* ValMap is abstract: dump Node (l, key, r, height, acc) through Obj *)
    let rs = Random.State.make (seed_of (field "seed" req)) in
    let m = ref ValMap.empty in
    let shape t =
      let rec go acc o =
        if Obj.is_int o then
          acc
        else (
          let k : int = Obj.obj (Obj.field o 1) in
          let h : int = Obj.obj (Obj.field o 3) in
          let a : Int64.t = Obj.obj (Obj.field o 4) in
          go (go (`List [ `Int k; `Int h; `String (Int64.to_string a) ] :: acc) (Obj.field o 0))
            (Obj.field o 2)
        )
      in
      `List (List.rev (go [] (Obj.repr t)))
    in
    let res =
      List.map
        (fun op ->
          match Yojson.Basic.Util.to_list op with
          | [ `String "add"; k; w ] ->
            m := ValMap.add (to_int k) (to_int w) !m;
            `Null
          | [ `String "remove"; k ] ->
            m := ValMap.remove (to_int k) !m;
            `Null
          | [ `String "mem"; k ] -> `Bool (ValMap.mem (to_int k) !m)
          | [ `String "total" ] -> `String (Int64.to_string (ValMap.total !m))
          | [ `String "shape" ] -> shape !m
          | [ `String "random" ] ->
            (match ValMap.random rs !m with
            | k -> `Int k
            | exception Invalid_argument s -> `String ("Invalid_argument " ^ s)
            | exception Not_found -> `String "Not_found")
          | _ -> failwith "unknown valmap op")
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res; "rng", `String (Lockstep.rng_fingerprint rs) ]
  | `String "intcollection" ->
    let rs = Random.State.make (seed_of (field "seed" req)) in
    let c = IntCollection.create 4 in
    let res =
      List.map
        (fun op ->
          match Yojson.Basic.Util.to_list op with
          | [ `String "add"; x ] ->
            IntCollection.add (to_int x) c;
            `Null
          | [ `String "remove"; x ] ->
            IntCollection.remove (to_int x) c;
            `Null
          | [ `String "mem"; x ] -> `Bool (IntCollection.mem (to_int x) c)
          | [ `String "size" ] -> `Int (IntCollection.size c)
          | [ `String "random" ] ->
            (match IntCollection.random rs c with
            | Some x -> `Int x
            | None -> `Null)
          | [ `String "fold" ] ->
            `List (List.rev (IntCollection.fold (fun x acc -> `Int x :: acc) c []))
          | _ -> failwith "unknown intcollection op")
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res; "rng", `String (Lockstep.rng_fingerprint rs) ]
  | `String "list_random" ->
    let rs = Random.State.make (seed_of (field "seed" req)) in
    let res =
      List.map
        (fun l ->
          let l = Yojson.Basic.Util.to_list l in
          match List_util.random rs l with
          | x -> x
          | exception Invalid_argument s -> `String ("Invalid_argument " ^ s))
        (Yojson.Basic.Util.to_list (field "lists" req))
    in
    `Assoc [ "results", `List res; "rng", `String (Lockstep.rng_fingerprint rs) ]
  | `String "printfp" ->
    (* [conv, precision, float-hex]; conv in e E f g G; or ["sof", x] *)
    let res =
      List.map
        (fun op ->
          match Yojson.Basic.Util.to_list op with
          | [ `String "sof"; x ] -> `String (string_of_float (to_float x))
          | [ `String c; p; x ] ->
            let p = to_int p and x = to_float x in
            `String
              (match c with
              | "e" -> Printf.sprintf "%.*e" p x
              | "E" -> Printf.sprintf "%.*E" p x
              | "f" -> Printf.sprintf "%.*f" p x
              | "g" -> Printf.sprintf "%.*g" p x
              | "G" -> Printf.sprintf "%.*G" p x
              | _ -> failwith "unknown conversion")
          | _ -> failwith "unknown printfp op")
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res ]
  | `String "nbr" ->
    let dec = function
      | `Assoc [ ("I", i) ] -> Nbr.I (to_int i)
      | `Assoc [ ("L", `String s) ] -> Nbr.I64 (Int64.of_string s)
      | `Assoc [ ("F", f) ] -> Nbr.F (to_float f)
      | _ -> failwith "bad nbr"
    in
    let enc = function
      | Nbr.I i -> `Assoc [ "I", `Int i ]
      | Nbr.I64 l -> `Assoc [ "L", `String (Int64.to_string l) ]
      | Nbr.F f -> `Assoc [ "F", fbits f ]
    in
    let bin = function
      | "add" -> Nbr.add
      | "sub" -> Nbr.sub
      | "mult" -> Nbr.mult
      | "min" -> Nbr.min
      | "max" -> Nbr.max
      | "rem" -> Nbr.rem
      | "internal_div" -> Nbr.internal_div
      | "div" -> Nbr.of_bin_alg_op Operator.DIV
      | "pow" -> Nbr.of_bin_alg_op Operator.POW
      | _ -> raise Not_found
    in
    let un = function
      | "succ" -> Nbr.succ
      | "pred" -> Nbr.pred
      | "neg" -> Nbr.neg
      | "log" -> Nbr.of_un_alg_op Operator.LOG
      | "sqrt" -> Nbr.of_un_alg_op Operator.SQRT
      | "exp" -> Nbr.of_un_alg_op Operator.EXP
      | "sin" -> Nbr.of_un_alg_op Operator.SINUS
      | "cos" -> Nbr.of_un_alg_op Operator.COSINUS
      | "tan" -> Nbr.of_un_alg_op Operator.TAN
      | "int" -> Nbr.of_un_alg_op Operator.INT
      | _ -> raise Not_found
    in
    let res =
      List.map
        (fun op ->
          try
            match Yojson.Basic.Util.to_list op with
            | [ `String "compare"; a; b ] -> `Int (Nbr.compare (dec a) (dec b))
            | [ `String "to_float"; a ] ->
              (match Nbr.to_float (dec a) with
              | Some f -> fbits f
              | None -> `Null)
            | [ `String "to_int"; a ] -> `Int (Nbr.to_int (dec a))
            | [ `String "is_zero"; a ] -> `Bool (Nbr.is_zero (dec a))
            | [ `String "print"; a ] -> `String (Format.asprintf "%a" Nbr.print (dec a))
            | [ `String "pretty_print"; a ] ->
              `String (Format.asprintf "%a" Nbr.pretty_print (dec a))
            | [ `String "print_option"; a ] ->
              `String (Format.asprintf "%a" Nbr.print_option (dec a))
            | [ `String "to_string"; a ] -> `String (Nbr.to_string (dec a))
            | [ `String "of_string"; `String s ] -> enc (Nbr.of_string s)
            | [ `String "to_yojson"; a ] -> `String (Yojson.Basic.to_string (Nbr.to_yojson (dec a)))
            | [ `String o; a; b ] -> enc (bin o (dec a) (dec b))
            | [ `String o; a ] -> enc (un o (dec a))
            | _ -> failwith "unknown nbr op"
          with
          | (Division_by_zero | Invalid_argument _ | Failure _ | Assert_failure _) as e ->
            `Assoc [ "exn", `String (Printexc.to_string e) ])
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res ]
  | `String "hashtbl" ->
    (* (int, unit) Hashtbl.t as used for changed_connectivity *)
    let h = ref (Hashtbl.create 32) in
    let res =
      List.map
        (fun op ->
          match Yojson.Basic.Util.to_list op with
          | [ `String "create"; n ] ->
            h := Hashtbl.create (to_int n);
            `Null
          | [ `String "replace"; k ] ->
            Hashtbl.replace !h (to_int k) ();
            `Null
          | [ `String "length" ] -> `Int (Hashtbl.length !h)
          | [ `String "reset" ] ->
            Hashtbl.reset !h;
            `Null
          | [ `String "fold" ] ->
            `List (List.rev (Hashtbl.fold (fun k () acc -> `Int k :: acc) !h []))
          | [ `String "hash"; k ] -> `Int (Hashtbl.hash (to_int k))
          | _ -> failwith "unknown hashtbl op")
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res ]
  | `String "lex" ->
    (* token stream of one file: [name, payload|null, start, end] where a
       position is [lnum, bol, cnum]; stops at EOF or at a Syntax_Error *)
    let v4 = to_int (field "syntax" req) = 4 in
    let file = Yojson.Basic.Util.to_string (field "file" req) in
    let names_const, names_block =
      if v4 then [|"EOF";"COMMA";"DOT";"OP_PAR";"CL_PAR";"OP_CUR";"CL_CUR";"OP_BRA";"CL_BRA";"AT";"SEMICOLON";"PLUS";"MINUS";"MULT";"DIV";"MOD";"MAX";"MIN";"SINUS";"COSINUS";"TAN";"POW";"ABS";"SQRT";"EXPONENT";"LOG";"OR";"AND";"NOT";"THEN";"ELSE";"DIFF";"EQUAL";"SMALLER";"GREATER";"TRUE";"FALSE";"INFINITY";"SHARP";"UNDERSCORE";"PIPE";"RAR";"LRAR";"LAR";"EMAX";"TMAX";"CPUTIME";"TIME";"EVENT";"NULL_EVENT";"COLON";"NEWLINE";"BACKSLASH";"SIGNATURE";"TOKEN";"INIT";"OBS";"PLOT";"PERT";"CONFIG";"APPLY";"DELETE";"INTRO";"SNAPSHOT";"STOP";"FLUX";"TRACK";"ASSIGN";"PRINTF";"PLOTENTRY";"SPECIES_OF";"DO";"REPEAT";"ALARM";"RUN";"LET";"GUARD_PARAM";"SHARP_OP_BRA";"IF";"CONFLICT";"WORKING_SET";"SEQUENTIAL_BOND"|], [|"INT";"FLOAT";"ID";"LABEL";"STRING";"SPACE";"COMMENT"|] else [|"EOF";"NEWLINE";"SEMICOLON";"COMMA";"DOT";"OP_PAR";"CL_PAR";"OP_CUR";"CL_CUR";"AT";"TYPE";"LAR";"CPUTIME";"EMAX";"TMAX";"PLOTENTRY";"DELETE";"INTRO";"TRACK";"DO";"SET";"REPEAT";"SPECIES_OF";"UNTIL";"LOG";"PLUS";"MULT";"MINUS";"MAX";"MIN";"DIV";"SINUS";"COSINUS";"TAN";"POW";"ABS";"MODULO";"SQRT";"EXPONENT";"INFINITY";"TIME";"EVENT";"NULL_EVENT";"PIPE";"EQUAL";"AND";"OR";"NOT";"GREATER";"SMALLER";"TRUE";"FALSE";"DIFF";"KAPPA_RAR";"KAPPA_LRAR";"KAPPA_LNK";"SIGNATURE";"INIT";"LET";"PLOT";"PERT";"OBS";"TOKEN";"CONFIG";"KAPPA_WLD";"KAPPA_SEMI";"FLUX";"ASSIGN";"PRINTF";"STOP";"SNAPSHOT";"RUN";"THEN";"ELSE";"ALARM";"APPLY"|], [|"INT";"ID";"KAPPA_MRK";"LABEL";"FLOAT";"STRING"|]
    in
    let ic = open_in_bin file in
    let lexbuf = Lexing.from_channel ic in
    let () =
      lexbuf.Lexing.lex_curr_p <- { lexbuf.Lexing.lex_curr_p with Lexing.pos_fname = file }
    in
    let pos p = `List [ `Int p.Lexing.pos_lnum; `Int p.Lexing.pos_bol; `Int p.Lexing.pos_cnum ] in
    let describe (t : Obj.t) =
      if Obj.is_int t then
        `List [ `String names_const.((Obj.obj t : int)); `Null ]
      else (
        let name = names_block.(Obj.tag t) in
        let f = Obj.field t 0 in
        let payload =
          if Obj.tag f = Obj.double_tag then
            fbits (Obj.obj f : float)
          else if Obj.is_int f then
            `Int (Obj.obj f : int)
          else
            `String (Obj.obj f : string)
        in
        `List [ `String name; payload ]
      )
    in
    let rec go acc =
      match
        if v4 then Obj.repr (Klexer4.token lexbuf) else Obj.repr (KappaLexer.token lexbuf)
      with
      | t ->
        let item =
          `List [ describe t; pos lexbuf.Lexing.lex_start_p; pos lexbuf.Lexing.lex_curr_p ]
        in
        if Obj.is_int t && (Obj.obj t : int) = 0 then
          List.rev (item :: acc), `Null
        else
          go (item :: acc)
      | exception ExceptionDefn.Syntax_Error (msg, loc) ->
        List.rev acc, `List [ `String (esc_bytes msg); `String (esc_bytes (Loc.to_string loc)) ]
      | exception Failure f -> List.rev acc, `Assoc [ "failure", `String f ]
    in
    let toks, err = go [] in
    close_in ic;
    `Assoc [ "tokens", `List toks; "lex_error", err ]
  | `String "parse" ->
    (* Klexer4.compile / KappaLexer.compile without the exit: either the
       compil JSON (plus a lossless round-trip check) or the error list *)
    let v4 = to_int (field "syntax" req) = 4 in
    let files = List.map Yojson.Basic.Util.to_string (Yojson.Basic.Util.to_list (field "files" req)) in
    let err_json l =
      `List (List.map (fun (msg, loc) -> `List [ `String (esc_bytes msg); `String (esc_bytes (Loc.to_string loc)) ]) l)
    in
    let exception Errors of (string * Loc.t) list in
    (try
       let compil =
         List.fold_left
           (fun compil file ->
             let ic = open_in_bin file in
             let lexbuf = Lexing.from_channel ic in
             let () =
               lexbuf.Lexing.lex_curr_p <- { lexbuf.Lexing.lex_curr_p with Lexing.pos_fname = file }
             in
             let compil = { compil with Ast.filenames = file :: compil.Ast.filenames } in
             let out =
               if v4 then (
                 let out, err = Klexer4.model lexbuf in
                 if err <> [] then raise (Errors err);
                 Cst.append_to_ast_compil out compil
               ) else (
                 try KappaParser.start_rule KappaLexer.token lexbuf compil
                 with ExceptionDefn.Syntax_Error e -> raise (Errors [ e ])
               )
             in
             close_in ic;
             out)
           Ast.empty_compil files
       in
       let j = Ast.compil_to_json compil in
       let back = Ast.compil_of_json (Yojson.Basic.from_string (Yojson.Basic.to_string j)) in
       `Assoc
         [
           "ok", `String (esc_bytes (Yojson.Basic.to_string j));
           "roundtrip", `Bool ({ back with Ast.volumes = compil.Ast.volumes } = compil);
         ]
     with
    | Errors l -> `Assoc [ "errors", err_json l ]
    | ExceptionDefn.Syntax_Error e -> `Assoc [ "errors", err_json [ e ] ]
    | ExceptionDefn.Internal_Error (msg, loc) ->
      `Assoc [ "internal_error", err_json [ (msg, loc) ] ])
  | `String "printers" ->
    (* Phase 5a: the model printers KaSim uses for its outputs, on the
       compile path of "compile". Each key holds the rendered text, or
       ["exn", ...] if the printer raised (the partial text is lost). *)
    let v4 = to_int (field "syntax" req) = 4 in
    let files = List.map Yojson.Basic.Util.to_string (Yojson.Basic.Util.to_list (field "files" req)) in
    let debug_mode = match field "debug" req with `Bool b -> b | _ -> false in
    let with_graph = match field "graph" req with `Bool b -> b | _ -> true in
    let pexn e =
      match e with
      | ExceptionDefn.Malformed_Decl (m, l) -> `List [ `String "Malformed_Decl"; `String (esc_bytes m); loc_json l ]
      | ExceptionDefn.Internal_Error (m, l) -> `List [ `String "Internal_Error"; `String (esc_bytes m); loc_json l ]
      | ExceptionDefn.Syntax_Error (m, l) -> `List [ `String "Syntax_Error"; `String (esc_bytes m); loc_json l ]
      | e -> `List [ `String "exn"; `String (esc_bytes (Printexc.to_string e)) ]
    in
    let txt f = try `String (esc_bytes (f ())) with e -> pexn e in
    let out = ref [] in
    let put k v = out := (k, v) :: !out in
    (try
       let ast =
         List.fold_left
           (fun compil file ->
             let ic = open_in_bin file in
             let lexbuf = Lexing.from_channel ic in
             lexbuf.Lexing.lex_curr_p <- { lexbuf.Lexing.lex_curr_p with Lexing.pos_fname = file };
             let compil = { compil with Ast.filenames = file :: compil.Ast.filenames } in
             let out =
               if v4 then (
                 let out, err = Klexer4.model lexbuf in
                 (match err with e :: _ -> raise (ExceptionDefn.Syntax_Error e) | [] -> ());
                 Cst.append_to_ast_compil out compil
               ) else
                 KappaParser.start_rule KappaLexer.token lexbuf compil
             in
             close_in ic;
             out)
           Ast.empty_compil files
       in
       let syntax_version = if v4 then Ast.V4 else Ast.V3 in
       let conf, _, _, _ = Configuration.parse ast.Ast.configurations in
       let warning ~pos:_ _ = () in
       let d = LKappa_compiler.compil_of_ast ~warning ~debug_mode:false ~syntax_version ~var_overwrite:[] ast in
       (* the compile_mode_on prints to Format.err_formatter, captured *)
       let b = Buffer.create 256 in
       let old = Format.pp_get_formatter_out_functions Format.err_formatter () in
       Format.pp_set_formatter_out_functions Format.err_formatter
         { old with Format.out_string = Buffer.add_substring b; out_flush = (fun () -> ()) };
       let res =
         try
           Ok
             (Eval.compile ~outputs:(fun _ -> ()) ~pause:(fun f -> f ()) ~return:(fun x -> x) ~debug_mode
                ~sharing:Pattern.Compatible_patterns ~compile_mode_on:true d.LKappa_compiler.agents_sig
                d.LKappa_compiler.counters_info d.LKappa_compiler.token_names d.LKappa_compiler.contact_map
                d.LKappa_compiler.result)
         with e -> Error e
       in
       Format.pp_print_flush Format.err_formatter ();
       Format.pp_set_formatter_out_functions Format.err_formatter old;
       put "compile_stderr" (`String (esc_bytes (Buffer.contents b)));
       let env, _, init_l = match res with Ok x -> x | Error e -> raise e in
       let pr p = txt (fun () -> Format.asprintf "%a" p env) in
       put "env0" (pr (Kappa_printer.env ~noCounters:false));
       put "env1" (pr (Kappa_printer.env ~noCounters:true));
       put "env_kappa" (pr (Kappa_printer.env_kappa ~noCounters:false));
       put "decompiled_env" (pr (Kappa_printer.decompiled_env ~noCounters:false));
       let legend nc =
         txt (fun () ->
             String.concat "\n"
               (Array.to_list
                  (Model.map_observables
                     (fun o -> Format.asprintf "@[<h>%a@]" (Kappa_printer.alg_expr ~noCounters:nc ~env) o)
                     env)))
       in
       put "legend0" (legend false);
       put "legend1" (legend true);
       let ast_rules nc =
         `List
           (List.init (Model.nb_syntactic_rules env + 1) (fun i ->
                txt (fun () -> Format.asprintf "%a" (Model.print_ast_rule ~noCounters:nc ~env) i)))
       in
       put "ast_rules0" (ast_rules false);
       put "ast_rules1" (ast_rules true);
       put "rules"
         (`List
            (List.init (Model.nb_rules env) (fun i ->
                 txt (fun () -> Format.asprintf "%a" (Model.print_rule ~noCounters:false ~env) i))));
       put "decompiled_rules"
         (`List
            (Array.to_list
               (Array.map
                  (fun r ->
                    txt (fun () ->
                        Format.asprintf "%a" (Kappa_printer.decompiled_rule ~noCounters:false ~full:true env) r))
                  (Array.init (Model.nb_rules env) (fun i -> Model.get_rule env i)))));
       put "mods"
         (`List
            (Array.to_list
               (Array.map
                  (fun p ->
                    `List
                      (List.map
                         (fun m -> txt (fun () -> Format.asprintf "%a" (Kappa_printer.modification ~noCounters:false ~env) m))
                         p.Primitives.effect))
                  (Array.init (Model.nb_perturbations env) (Model.get_perturbation env)))));
       put "cycles"
         (txt (fun () -> Format.asprintf "%a" (Contact_map.print_cycles (Model.signatures env)) d.LKappa_compiler.contact_map));
       put "domain" (txt (fun () -> Format.asprintf "%a" (Pattern.Env.print ~noCounters:debug_mode) (Model.domain env)));
       let conf =
         {
           conf with
           Configuration.seed = Some 42;
           Configuration.plotPeriod =
             Some (match conf.Configuration.plotPeriod with None -> Configuration.DT 1. | Some p -> p);
           Configuration.outputFileName =
             Some (match conf.Configuration.outputFileName with None -> "data.csv" | Some s -> s);
         }
       in
       put "inputs"
         (txt (fun () ->
              let b = Buffer.create 256 in
              let f = Format.formatter_of_buffer b in
              Data.print_initial_inputs conf env f init_l;
              Format.pp_print_flush f ();
              Buffer.contents b));
       if with_graph then put "graph"
         (txt (fun () ->
              let counter = Counter.create ~plot_period:(Configuration.DT 1.) ~nb_rules:(Model.nb_rules env) () in
              let _, graph, _ =
                Eval.build_initial_state ~bind:(fun x f -> f x) ~return:(fun x -> x) ~debug_mode:false
                  ~outputs:(fun _ -> ()) counter env ~with_trace:false ~with_delta_activities:false
                  (Random.State.make [| 42 |]) init_l
              in
              Format.asprintf "%a" (Rule_interpreter.print env) graph))
     with e -> put "error" (pexn e));
    `Assoc (List.rev !out)
  | `String "compile" ->
    (* Cli_init: parse, LKappa_compiler.compil_of_ast, Eval.compile, then
       Model.overwrite_vars [] (interactive) and Model.propagate_constant
       (batch). Every stage is dumped; the first exception stops. *)
    let v4 = to_int (field "syntax" req) = 4 in
    let files = List.map Yojson.Basic.Util.to_string (Yojson.Basic.Util.to_list (field "files" req)) in
    let sharing =
      match field "sharing" req with
      | `String "none" -> Pattern.No_sharing
      | `String "max" -> Pattern.Max_sharing
      | _ -> Pattern.Compatible_patterns
    in
    let var_overwrite =
      match field "var_overwrite" req with
      | `List l ->
        List.map
          (function
            | `List [ `String n; v ] -> n, Nbr.of_string (Yojson.Basic.Util.to_string v)
            | _ -> failwith "var_overwrite")
          l
      | _ -> []
    in
    let stop_after = match field "stop_after" req with `String s -> Some s | _ -> None in
    let opt_float k = match field k req with `Null -> None | j -> Some (to_float j) in
    let opt_int k = match field k req with `Null -> None | j -> Some (to_int j) in
    let warnings = ref [] in
    let logs = ref [] in
    let warning ~pos msg = warnings := `List [ `String (render_fmt msg); loc_json pos ] :: !warnings in
    let outputs = function
      | Data.Warning (pos, msg) ->
        warnings :=
          `List [ `String (render_fmt msg); (match pos with None -> `Null | Some p -> loc_json p) ] :: !warnings
      | Data.Log s -> logs := `String (esc_bytes s) :: !logs
      | Data.DIN _ | Data.DeltaActivities _ | Data.Plot _ | Data.Print _ | Data.TraceStep _ | Data.Snapshot _
      | Data.Species _ ->
        ()
    in
    let stages = ref [] in
    let stage k v = stages := (k, v) :: !stages in
    let exn_json e =
      match e with
      | ExceptionDefn.Malformed_Decl (m, l) -> `List [ `String "Malformed_Decl"; `String (esc_bytes m); loc_json l ]
      | ExceptionDefn.Internal_Error (m, l) -> `List [ `String "Internal_Error"; `String (esc_bytes m); loc_json l ]
      | ExceptionDefn.Syntax_Error (m, l) -> `List [ `String "Syntax_Error"; `String (esc_bytes m); loc_json l ]
      | e -> `List [ `String "exn"; `String (esc_bytes (Printexc.to_string e)) ]
    in
    (try
       let ast =
         List.fold_left
           (fun compil file ->
             let ic = open_in_bin file in
             let lexbuf = Lexing.from_channel ic in
             lexbuf.Lexing.lex_curr_p <- { lexbuf.Lexing.lex_curr_p with Lexing.pos_fname = file };
             let compil = { compil with Ast.filenames = file :: compil.Ast.filenames } in
             let out =
               if v4 then (
                 let out, err = Klexer4.model lexbuf in
                 (match err with e :: _ -> raise (ExceptionDefn.Syntax_Error e) | [] -> ());
                 Cst.append_to_ast_compil out compil
               ) else
                 KappaParser.start_rule KappaLexer.token lexbuf compil
             in
             close_in ic;
             out)
           Ast.empty_compil files
       in
       let syntax_version = if v4 then Ast.V4 else Ast.V3 in
       let _conf = Configuration.parse ast.Ast.configurations in
       (* with stop_after: mark that parsing and Configuration.parse succeeded *)
       if stop_after <> None then stage "configured" (`Bool true);
       let d = LKappa_compiler.compil_of_ast ~warning ~debug_mode:false ~syntax_version ~var_overwrite ast in
       stage "ast_compiled" (ast_compiled_to_json d);
       if stop_after = Some "ast_compiled" then raise Stop_after;
       let env, has_tracking, init_l =
         Eval.compile ~outputs ~pause:(fun f -> f ()) ~return:(fun x -> x) ~debug_mode:false ~sharing
           ~compile_mode_on:false d.LKappa_compiler.agents_sig d.LKappa_compiler.counters_info
           d.LKappa_compiler.token_names d.LKappa_compiler.contact_map d.LKappa_compiler.result
       in
       let files_arr = Array.of_list ("" :: d.LKappa_compiler.result.Ast.filenames) in
       let filenames =
         Tools.array_fold_lefti (fun i m x -> Mods.StringMap.add x i m) Mods.StringMap.empty files_arr
       in
       stage "model" (Model.to_yojson env);
       stage "model_extra" (model_extra_json ~filenames env);
       stage "has_tracking" (`Bool has_tracking);
       stage "init"
         (`List
            (List.map
               (fun (a, r) ->
                 `List
                   [
                     Alg_expr.e_to_yojson ~filenames
                       (JsonUtil.of_list (JsonUtil.of_array Pattern.id_to_yojson))
                       JsonUtil.of_int a;
                     Primitives.rule_to_yojson ~filenames r;
                   ])
               init_l));
       stage "dump_cc" (`String (Yojson.Basic.to_string (Pattern.Env.to_yojson (Model.domain env))));
       stage "model_interactive" (Model.to_yojson (Model.overwrite_vars [] env));
       let batch =
         Model.propagate_constant ~warning ?max_time:(opt_float "max_time") ?max_events:(opt_int "max_events")
           ~updated_vars:d.LKappa_compiler.updated_alg_vars ~alg_overwrite:[] env
       in
       stage "model_batch" (Model.to_yojson batch)
     with
    | Stop_after -> ()
    | e -> stage "error" (exn_json e));
    `Assoc
      (List.rev !stages
      @ [ "warnings", `List (List.rev !warnings); "logs", `List (List.rev !logs) ])
  | `String "signature" ->
    (* Signature / NamedDecls lookups on a Signature.to_json value (sent as
       text: the reader depends on key order); each op answers its result or
       the exception it raised *)
    let sigs = Signature.of_json (Yojson.Basic.from_string (Yojson.Basic.Util.to_string (field "sig" req))) in
    let d s = s, Loc.dummy in
    let i = to_int in
    let str = Yojson.Basic.Util.to_string in
    let res =
      List.map
        (fun op ->
          try
            match op with
            | `List [ `String "num_of_agent"; a ] -> `Int (Signature.num_of_agent (d (str a)) sigs)
            | `List [ `String "agent_of_num"; a ] -> `String (Signature.agent_of_num (i a) sigs)
            | `List [ `String "id_of_site"; a; s ] -> `Int (Signature.id_of_site (d (str a)) (d (str s)) sigs)
            | `List [ `String "num_of_site"; a; s ] ->
              `Int (Signature.num_of_site (d (str s)) (Signature.get sigs (i a)))
            | `List [ `String "site_of_id"; a; s ] -> `String (Signature.site_of_num (i s) (Signature.get sigs (i a)))
            | `List [ `String "id_of_internal_state"; a; s; v ] ->
              `Int (Signature.id_of_internal_state (d (str a)) (d (str s)) (d (str v)) sigs)
            | `List [ `String "num_of_internal_state"; a; s; v ] ->
              `Int (Signature.num_of_internal_state (i s) (d (str v)) (Signature.get sigs (i a)))
            | `List [ `String "internal_state_of_id"; a; s; v ] ->
              `String (Signature.internal_state_of_site_id (i s) (i v) (Signature.get sigs (i a)))
            | `List [ `String "internal_states_number"; a; s ] -> `Int (Signature.internal_states_number (i a) (i s) sigs)
            | `List [ `String "default_internal_state"; a; s ] ->
              (match Signature.default_internal_state (i a) (i s) sigs with None -> `Null | Some x -> `Int x)
            | `List [ `String "allowed_link"; a; s; b; t ] -> `Bool (Signature.allowed_link (i a) (i s) (i b) (i t) sigs)
            | `List [ `String "site_is_counter"; a; s ] -> `Bool (Signature.site_is_counter sigs (i a) (i s))
            | `List [ `String "arity"; a ] -> `Int (Signature.arity sigs (i a))
            | `List [ `String "counter_agent" ] ->
              let c = Signature.get_counter_agent_info sigs in
              `List [ `Int c.Signature.id; `Int (fst c.Signature.ports); `Int (snd c.Signature.ports) ]
            | `List [ `String "named_decls"; `List l ] ->
              let nd = NamedDecls.create (Array.of_list (List.map (fun x -> (str x, Loc.dummy), ()) l)) in
              `Int (NamedDecls.size nd)
            | _ -> failwith "unknown signature op"
          with
          | ExceptionDefn.Malformed_Decl (m, _) -> `List [ `String "Malformed_Decl"; `String (esc_bytes m) ]
          | e -> `List [ `String "exn"; `String (esc_bytes (Printexc.to_string e)) ])
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res ]
  | `String "parse_trace" ->
    (* parse one file with Parsing.set_trace on: the engine trace goes to
       stderr (run in a fresh process); the result summarises the errors *)
    let v4 = to_int (field "syntax" req) = 4 in
    let file = Yojson.Basic.Util.to_string (field "file" req) in
    let ic = open_in_bin file in
    let lexbuf = Lexing.from_channel ic in
    let () =
      lexbuf.Lexing.lex_curr_p <- { lexbuf.Lexing.lex_curr_p with Lexing.pos_fname = file }
    in
    let _ = Parsing.set_trace true in
    let res =
      try
        if v4 then (
          let _, err = Klexer4.model lexbuf in
          `Int (List.length err)
        ) else (
          let _ = KappaParser.start_rule KappaLexer.token lexbuf Ast.empty_compil in
          `Int 0
        )
      with e -> `String (esc_bytes (Printexc.to_string e))
    in
    let _ = Parsing.set_trace false in
    close_in ic;
    `Assoc [ "result", res ]
  | `String "printf" ->
    let res =
      List.map
        (fun op ->
          match Yojson.Basic.Util.to_list op with
          | [ `String fmt; x ] ->
            let f = to_float x in
            `String
              (match fmt with
              | "%E" -> Printf.sprintf "%E" f
              | "%e" -> Printf.sprintf "%e" f
              | "%f" -> Printf.sprintf "%f" f
              | "%g" -> Printf.sprintf "%g" f
              | "%.5f" -> Printf.sprintf "%.5f" f
              | "%.17g" -> Printf.sprintf "%.17g" f
              | "string_of_float" -> string_of_float f
              | "Nbr.print" ->
                Format.asprintf "%a" Nbr.print (Nbr.F f)
              | _ -> failwith ("unknown format " ^ fmt))
          | _ -> failwith "unknown printf op")
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res ]
  | `String "format" ->
    let to_s = Yojson.Basic.Util.to_string in
    let buf = Buffer.create 256 in
    let ppf = Format.formatter_of_buffer buf in
    let res =
      List.map
        (fun op ->
          (match Yojson.Basic.Util.to_list op with
          | [ `String "margin"; n ] -> Format.pp_set_margin ppf (to_int n)
          | [ `String "max_indent"; n ] -> Format.pp_set_max_indent ppf (to_int n)
          | [ `String "max_boxes"; n ] -> Format.pp_set_max_boxes ppf (to_int n)
          | [ `String "open"; `String k; n ] ->
            let n = to_int n in
            (match k with
            | "h" -> Format.pp_open_hbox ppf ()
            | "v" -> Format.pp_open_vbox ppf n
            | "hv" -> Format.pp_open_hvbox ppf n
            | "hov" -> Format.pp_open_hovbox ppf n
            | _ -> Format.pp_open_box ppf n)
          | [ `String "close" ] -> Format.pp_close_box ppf ()
          | [ `String "str"; s ] -> Format.pp_print_string ppf (to_s s)
          | [ `String "str_as"; n; s ] -> Format.pp_print_as ppf (to_int n) (to_s s)
          | [ `String "break"; w; o ] -> Format.pp_print_break ppf (to_int w) (to_int o)
          | [ `String "fnl" ] -> Format.pp_force_newline ppf ()
          | [ `String "ifnl" ] -> Format.pp_print_if_newline ppf ()
          | [ `String "flush" ] -> Format.pp_print_flush ppf ()
          | [ `String "newline" ] -> Format.pp_print_newline ppf ()
          | [ `String "topen" ] -> Format.pp_open_tbox ppf ()
          | [ `String "tclose" ] -> Format.pp_close_tbox ppf ()
          | [ `String "tbreak"; w; o ] -> Format.pp_print_tbreak ppf (to_int w) (to_int o)
          | [ `String "stab" ] -> Format.pp_set_tab ppf ()
          | [ `String "fmt"; f ] ->
            Format.fprintf ppf (Scanf.format_from_string (to_s f) "")
          | [ `String "fmt_s"; f; a ] ->
            Format.fprintf ppf (Scanf.format_from_string (to_s f) "%s") (to_s a)
          | [ `String "fmt_d"; f; a ] ->
            Format.fprintf ppf (Scanf.format_from_string (to_s f) "%d") (to_int a)
          | [ `String "fmt_a"; f; a ] ->
            Format.fprintf ppf (Scanf.format_from_string (to_s f) "%a")
              Format.pp_print_string (to_s a)
          | _ -> failwith "unknown format op");
          `Null)
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    ignore res;
    Format.pp_print_flush ppf ();
    `Assoc [ "out", `String (Buffer.contents buf) ]
  | `String "cc_readback" ->
    (* Phase 3c: Pattern.Env.of_yojson of a dump_cc text, and the recogn_nav
       it recomputes for each domain point. *)
    let env = Pattern.Env.of_yojson (Yojson.Basic.from_string (Yojson.Basic.Util.to_string (field "env" req))) in
    let points : Obj.t array = Obj.obj (Obj.field (Obj.repr env) 4) in
    `Assoc
      [
        ( "recogn_nav",
          `List
            (Array.to_list
               (Array.map (fun p -> Navigation.to_yojson (cc_recogn_nav (Obj.obj (Obj.field p 0)))) points)) );
        "env", `String (Yojson.Basic.to_string (Pattern.Env.to_yojson env));
      ]
  | `String "cc_build" ->
    (* Phase 3c: build a Pattern.PreEnv from LKappa rules / mixtures through
       Pattern_compiler, finalize it, and dump everything. JSON inputs are
       sent as text (the OCaml readers are key-order sensitive). The contact
       map is Contact_map.to_yojson text: the unpatched of_yojson reverses
       both array levels (UB-13), so its result is reversed back here,
       unless it already writes the text back (an oracle built with the
       UB-13 fix). Stops at the first exception. *)
    let str k = Yojson.Basic.Util.to_string (field k req) in
    let jstr k = Yojson.Basic.from_string (str k) in
    let filenames = Array.of_list (List.map Yojson.Basic.Util.to_string (Yojson.Basic.Util.to_list (field "filenames" req))) in
    let sigs = Signature.of_json (jstr "sigs") in
    let contact_map =
      let j = jstr "contact_map" in
      let cm = Contact_map.of_yojson j in
      if Contact_map.to_yojson cm = j then cm
      else
        Array.map (fun a -> Array.of_list (List.rev (Array.to_list a)))
          (Array.of_list (List.rev (Array.to_list cm)))
    in
    let counters_info = Counters_info.of_yojson ~filenames (jstr "counters_info") in
    let sharing =
      match field "sharing" req with
      | `String "none" -> Pattern.No_sharing
      | `String "max" -> Pattern.Max_sharing
      | _ -> Pattern.Compatible_patterns
    in
    let exn_json = function
      | ExceptionDefn.Malformed_Decl (m, l) -> `List [ `String "Malformed_Decl"; `String (esc_bytes m); loc_json l ]
      | ExceptionDefn.Internal_Error (m, l) -> `List [ `String "Internal_Error"; `String (esc_bytes m); loc_json l ]
      | e -> `List [ `String "exn"; `String (esc_bytes (Printexc.to_string e)) ]
    in
    let ma = Matching.Agent.to_yojson in
    let tr = function
      | Primitives.Transformation.Agent a -> `Assoc [ "Agent", ma a ]
      | Primitives.Transformation.Freed (a, s) -> `Assoc [ "Freed", `List [ ma a; `Int s ] ]
      | Primitives.Transformation.Linked ((a, s), (b, t)) ->
        `Assoc [ "Linked", `List [ ma a; `Int s; ma b; `Int t ] ]
      | Primitives.Transformation.NegativeWhatEver (a, s) -> `Assoc [ "NegativeWhatEver", `List [ ma a; `Int s ] ]
      | Primitives.Transformation.PositiveInternalized (a, s, i) ->
        `Assoc [ "PositiveInternalized", `List [ ma a; `Int s; `Int i ] ]
      | Primitives.Transformation.NegativeInternalized (a, s) ->
        `Assoc [ "NegativeInternalized", `List [ ma a; `Int s ] ]
    in
    let origin_json = function
      | None -> `Null
      | Some o -> Operator.rev_dep_to_yojson o
    in
    let ccs_json a = `List (Array.to_list (Array.map (fun (id, _) -> Pattern.id_to_yojson id) a)) in
    let results = ref [] in
    let out = ref [] in
    (try
       let preenv =
         List.fold_left
           (fun preenv item ->
             let origin =
               match field "origin" item with `Null -> None | j -> Some (Operator.rev_dep_of_yojson j)
             in
             let _, rule = LKappa.rule_of_json ~filenames (Yojson.Basic.from_string (Yojson.Basic.Util.to_string (field "rule" item))) in
             match field "kind" item with
             | `String "mixture" ->
               let preenv', l =
                 Pattern_compiler.connected_components_sum_of_ambiguous_mixture ~debug_mode:false
                   ~compile_mode_on:false contact_map preenv ?origin rule.LKappa.r_mix
               in
               results :=
                 `List
                   (List.map
                      (fun (ccs, tests) ->
                        `List
                          [ ccs_json ccs;
                            `List (List.map (fun l -> `List (List.map (Instantiation.test_to_json ma) l)) tests) ])
                      l)
                 :: !results;
               preenv'
             | _ ->
               let rules, (preenv', origin') =
                 Pattern_compiler.connected_components_sum_of_ambiguous_rule ~debug_mode:false
                   ~compile_mode_on:false contact_map preenv ?origin rule.LKappa.r_mix rule.LKappa.r_created
               in
               results :=
                 `Assoc
                   [
                     ( "rules",
                       `List
                         (List.map
                            (fun ((o, ccs, ev, (rm, ad)), b) ->
                              `List
                                [ origin_json o; ccs_json ccs; Instantiation.event_to_json ma ev;
                                  `List (List.map tr rm); `List (List.map tr ad); `Bool b ])
                            rules) );
                     "origin", origin_json origin';
                   ]
                 :: !results;
               preenv')
           (Pattern.PreEnv.empty sigs counters_info)
           (Yojson.Basic.Util.to_list (field "items" req))
       in
       let env, stat = Pattern.finalize ~debug_mode:false ~sharing preenv contact_map in
       out :=
         [
           "env", `String (Yojson.Basic.to_string (Pattern.Env.to_yojson env));
           "stat", `List [ `Int stat.Pattern.PreEnv.stat_nodes; `Int stat.Pattern.PreEnv.stat_nav_steps ];
           "print", `String (esc_bytes (Format.asprintf "%a" (Pattern.Env.print ~noCounters:false) env));
           ( "recogn_nav",
             let dom = Obj.repr env in
             let points : Obj.t array = Obj.obj (Obj.field dom 4) in
             `List
               (Array.to_list
                  (Array.map (fun p -> Navigation.to_yojson (cc_recogn_nav (Obj.obj (Obj.field p 0)))) points)) );
         ]
     with e -> out := [ "error", exn_json e ]);
    `Assoc (("results", `List (List.rev !results)) :: !out)
  | `String "counter" ->
    let c = counter_of_json (field "counter" req) in
    let res =
      List.map
        (fun op -> try `List [ counter_op c op ] with e -> `List [ `Null; sg_exn e ])
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res ]
  | `String "sitegraph" ->
    (* one interpreter for Edges, Matching, Instances and Expr_interpreter ops *)
    let env =
      match field "files" req with
      | `List _ ->
        Some (compile_env (to_int (field "syntax" req) = 4)
                (List.map Yojson.Basic.Util.to_string (Yojson.Basic.Util.to_list (field "files" req))))
      | _ -> None
    in
    let sigs =
      match env with
      | Some e -> Model.signatures e
      | None -> Signature.of_json (Yojson.Basic.from_string (Yojson.Basic.Util.to_string (field "sig" req)))
    in
    let rs = Random.State.make (seed_of (field "seed" req)) in
    let g = ref (Edges.empty ~with_connected_components:(Yojson.Basic.Util.to_bool (field "ccs" req))) in
    let get_env () = match env with Some e -> e | None -> failwith "no model" in
    let insts = lazy (Instances.empty (get_env ())) in
    let unary = lazy (Model.unary_patterns (get_env ())) in
    let mod_conn : Roots.mod_ccs_cache = Hashtbl.create 32 in
    let last_change = ref `None in
    let counter = ref (Counter.create ~plot_period:(Configuration.DE 1) ~nb_rules:1 ()) in
    let tokens = ref [||] in
    let i = to_int in
    let domain () = Model.domain (get_env ()) in
    let do_op op =
      match Yojson.Basic.Util.to_list op with
      | [ `String "add_agent"; ty ] -> let id, g' = Edges.add_agent sigs (i ty) !g in g := g'; `Int id
      | [ `String "add_agent"; ty; id ] -> let id, g' = Edges.add_agent ~id:(i id) sigs (i ty) !g in g := g'; `Int id
      | [ `String "add_free"; a; s ] -> g := Edges.add_free (i a) (i s) !g; `Null
      | [ `String "add_internal"; a; s; v ] -> g := Edges.add_internal (i a) (i s) (i v) !g; `Null
      | [ `String "add_link"; a; ta; s; b; tb; t ] ->
        let g', o = Edges.add_link (i a, i ta) (i s) (i b, i tb) (i t) !g in
        g := g'; last_change := `Merge o; (match o with None -> `Null | Some p -> j_pair p)
      | [ `String "remove_agent"; a ] -> g := Edges.remove_agent (i a) !g; `Null
      | [ `String "remove_free"; a; s ] -> g := Edges.remove_free (i a) (i s) !g; `Null
      | [ `String "remove_internal"; a; s ] -> let v, g' = Edges.remove_internal (i a) (i s) !g in g := g'; `Int v
      | [ `String "remove_link"; a; s; b; t ] ->
        let g', o = Edges.remove_link (i a) (i s) (i b) (i t) !g in
        g := g'; last_change := `Split o; (match o with None -> `Null | Some p -> j_pair p)
      | [ `String "is_agent"; a; t ] -> `Bool (Edges.is_agent (i a, i t) !g)
      | [ `String "is_agent_id"; a ] -> `Bool (Edges.is_agent_id (i a) !g)
      | [ `String "is_free"; a; s ] -> `Bool (Edges.is_free (i a) (i s) !g)
      | [ `String "is_internal"; v; a; s ] -> `Bool (Edges.is_internal (i v) (i a) (i s) !g)
      | [ `String "link_exists"; a; s; b; t ] -> `Bool (Edges.link_exists (i a) (i s) (i b) (i t) !g)
      | [ `String "exists_fresh"; a; s; ty; t ] -> j_int_opt (Edges.exists_fresh (i a) (i s) (i ty) (i t) !g)
      | [ `String "link_destination"; a; s ] ->
        (match Edges.link_destination (i a) (i s) !g with
         | None -> `Null | Some (ag, s') -> `List [ j_agent ag; `Int s' ])
      | [ `String "get_internal"; a; s ] -> `Int (Edges.get_internal (i a) (i s) !g)
      | [ `String "get_sites"; a ] -> `Int (Edges.get_sites (i a) !g)
      | [ `String "get_sort"; a ] -> `Int (Edges.get_sort (i a) !g)
      | [ `String "get_cc"; a ] -> j_int_opt (Edges.get_connected_component (i a) !g)
      | [ `String "same_cc"; a; b ] -> `Bool (Edges.in_same_connected_component (i a) (i b) !g)
      | [ `String "neighbors"; a ] ->
        let l = ref [] in Edges.iter_neighbors (fun x -> l := j_agent x :: !l) (i a) !g; `List (List.rev !l)
      | [ `String "all_agents"; t ] ->
        let t = i t in j_coll (Edges.all_agents_where (fun (_, ty) -> t < 0 || ty = t) !g)
      | [ `String "stats" ] -> `Int (Edges.stats !g).Edges.nb_agents
      | [ `String "species"; r ] ->
        `String (User_graph.string_of_connected_component (Edges.species ~debug_mode:false sigs (i r) !g))
      | [ `String "snapshot"; `Bool raw ] ->
        `List
          (List.map
             (fun (n, cc) -> `List [ `Int n; `String (User_graph.string_of_connected_component cc) ])
             (Edges.build_user_snapshot ~debug_mode:false ~raw sigs !g))
      | [ `String "are_connected"; d; x; y ] ->
        let max_distance = match d with `Null -> None | d -> Some (i d) in
        (match Edges.are_connected ?max_distance !g (agents_of_json x) (agents_of_json y) with
         | None -> `Null | Some p -> j_path p)
      | [ `String "is_valid_path"; p ] -> `Bool (Edges.is_valid_path (path_of_json p) !g)
      (* matching *)
      | [ `String "roots_of"; cc ] -> j_coll (Matching.roots_of ~debug_mode:false (domain ()) !g (pid (i cc)))
      | [ `String "reconstruct_renaming"; cc; r ] ->
        j_renaming (Matching.reconstruct_renaming ~debug_mode:false (domain ()) !g (pid (i cc)) (i r))
      | [ `String "is_root_of"; a; t; cc ] -> `Bool (Matching.is_root_of ~debug_mode:false (domain ()) !g (i a, i t) (pid (i cc)))
      | [ `String "concretize"; a; t; cc ] ->
        (match Navigation.concretize ~debug_mode:false (i a, i t) !g (Pattern.Env.to_navigation (domain ()) (pid (i cc))) with
         | None -> `Null
         | Some l -> `List (List.map (fun ((x, s), ar) -> `List [ `List [ `Int x; `Int s ]; j_conc_arrow ar ]) l))
      | [ `String "check_edges"; cc; a; t ] ->
        (* concretize then Navigation.check_edge on every abstract step with the
           renaming built by imperative_edge_is_valid *)
        let nav = Pattern.Env.to_navigation (domain ()) (pid (i cc)) in
        let inj = Renaming.empty () in
        let root = ref (Some (i a, i t)) in
        `List
          (List.map
             (fun st ->
               let ok = Navigation.imperative_edge_is_valid ~debug_mode:false ?root:!root inj !g st in
               root := None;
               `List [ `Bool ok; j_renaming inj ])
             nav)
      | [ `String "obs_sweep" ] ->
        let dom = domain () in
        let acc = ref (([], Operator.DepSet.empty), Matching.empty_cache) in
        let ags = IntCollection.fold (fun x acc -> x :: acc) (Edges.all_agents_where (fun _ -> true) !g) [] in
        let err = ref `Null in
        (try
           List.iter
             (fun a ->
               let node = a, Edges.get_sort a !g in
               acc := Matching.observables_from_agent dom !g !acc node;
               for s = 0 to Edges.get_sites a !g - 1 do
                 (match Edges.link_destination a s !g with
                  | Some (n', s') -> acc := Matching.observables_from_link ~debug_mode:false dom !g !acc node s n' s'
                  | None -> acc := Matching.observables_from_free ~debug_mode:false dom !g !acc node s);
                 match Edges.get_internal a s !g with
                 | v -> acc := Matching.observables_from_internal ~debug_mode:false dom !g !acc node s v
                 | exception Failure _ -> ()
               done)
             ags
         with e -> err := sg_exn e);
        let (obs, deps), _ = !acc in
        `List
          [ `List (List.map (fun (p, (r, t)) -> `List [ `Int (ipid p); `Int r; `Int t ]) obs);
            Operator.depset_to_yojson deps; !err ]
      | [ `String "rule_instances"; r; lim ] ->
        let dom = domain () in
        let rule = Model.get_rule (get_env ()) (i r) in
        let ccs = rule.Primitives.connected_components in
        let roots = Array.map (fun cc -> IntCollection.fold (fun x acc -> x :: acc) (Matching.roots_of ~debug_mode:false dom !g cc) []) ccs in
        let out = ref [] and n = ref 0 in
        let rec go k m acc =
          if !n < i lim then
            if k = Array.length ccs then (
              incr n;
              out := `List [ j_ints (List.rev acc);
                             (match m with None -> `Null | Some m -> j_matching ~domain:dom ccs m) ] :: !out)
            else
              List.iter
                (fun root ->
                  let m' =
                    match m with
                    | None -> None
                    | Some m -> Matching.reconstruct ~debug_mode:false dom !g m k ccs.(k) root
                  in
                  go (k + 1) m' (root :: acc))
                roots.(k)
        in
        go 0 (Some Matching.empty) [];
        `List (List.rev !out)
      (* roots / instances *)
      | [ `String "incorporate"; cc ] ->
        let cc = pid (i cc) in
        Instances.incorporate_extra_pattern (Lazy.force insts) cc (Matching.roots_of ~debug_mode:false (domain ()) !g cc); `Null
      | [ `String "update_roots"; `Bool add; p; r ] ->
        Instances.update_roots (Lazy.force insts) add (Lazy.force unary) !g mod_conn (pid (i p)) (i r); `Null
      | [ `String "apply_last" ] ->
        (match !last_change with
         | `None -> ()
         | `Merge o -> Instances.merge_cc (Lazy.force insts) ~mod_connectivity_store:mod_conn o
         | `Split o -> Instances.break_apart_cc (Lazy.force insts) !g ~mod_connectivity_store:mod_conn o);
        `Null
      | [ `String "merge_cc"; a; b ] -> Instances.merge_cc (Lazy.force insts) ~mod_connectivity_store:mod_conn (Some (i a, i b)); `Null
      | [ `String "break_apart"; a; b ] ->
        Instances.break_apart_cc (Lazy.force insts) !g ~mod_connectivity_store:mod_conn (Some (i a, i b)); `Null
      | [ `String "is_valid"; p; r ] -> `Bool (Instances.is_valid (Lazy.force insts) (pid (i p)) (i r))
      | [ `String "number"; `List ps ] ->
        `Int (Instances.number_of_instances (Lazy.force insts) (Array.of_list (List.map (fun p -> pid (i p)) ps)))
      | [ `String "unary_count"; p1; p2; cc ] ->
        `Int (Instances.number_of_unary_instances_in_cc (Lazy.force insts) (pid (i p1), pid (i p2)) (i cc))
      | [ `String "pick_unary"; p1; p2; cc ] ->
        j_pair (Instances.pick_unary_instance_in_cc (Lazy.force insts) rs (pid (i p1), pid (i p2)) (i cc))
      | [ `String "fold_picked"; `List ps ] ->
        (match
           Instances.fold_picked_instance (Lazy.force insts) rs (Array.of_list (List.map (fun p -> pid (i p)) ps))
             ~init:[] (fun k p r acc -> Some (`List [ `Int k; `Int (ipid p); `Int r ] :: acc))
         with
         | None -> `Null | Some l -> `List (List.rev l))
      | [ `String "fold_instances"; `List ps; ex ] ->
        let excp = match ex with `List [ p; r ] -> Some (pid (i p), i r) | _ -> None in
        let l =
          Instances.fold_instances ?excp (Lazy.force insts) (Array.of_list (List.map (fun p -> pid (i p)) ps))
            ~init:[] (fun tab acc -> j_ints (Array.to_list tab) :: acc)
        in
        `List (List.rev l)
      | [ `String "fold_unary"; p1; p2 ] ->
        `List (List.rev (Instances.fold_unary_instances (Lazy.force insts) (pid (i p1), pid (i p2)) ~init:[]
                           (fun pr acc -> j_pair pr :: acc)))
      | [ `String "of_pattern"; p ] ->
        let r : Roots.t = Obj.obj (Obj.field (Obj.repr (Lazy.force insts)) 0) in
        j_coll (Roots.of_pattern (pid (i p)) r)
      | [ `String "of_unary"; p ] ->
        let r : Roots.t = Obj.obj (Obj.field (Obj.repr (Lazy.force insts)) 0) in
        `List (List.map (fun (cc, s) -> `List [ `Int cc; intset_shape s ]) (Mods.IntMap.bindings (Roots.of_unary_pattern (pid (i p)) r)))
      | [ `String "mod_conn" ] -> j_ints (List.rev (Hashtbl.fold (fun k () acc -> k :: acc) mod_conn []))
      | [ `String "rng" ] -> `String (Lockstep.rng_fingerprint rs)
      (* expressions *)
      | [ `String "set_counter"; c ] -> counter := counter_of_json c; `Null
      | [ `String "counter_op"; o ] -> counter_op !counter o
      | [ `String "set_tokens"; `List l ] -> tokens := Array.of_list (List.map nbr_of_json l); `Null
      | [ `String "eval_all"; t ] ->
        let e = get_env () in
        let time = match t with `Null -> None | t -> Some (to_float t) in
        let get_mix l =
          Nbr.I (List.fold_left (fun ac x -> ac + Instances.number_of_instances (Lazy.force insts) x) 0 l)
        in
        let get_tok k = !tokens.(k) in
        let ev x = try j_nbr (Expr_interpreter.value_alg !counter ?time ~get_alg:(Model.get_alg e) ~get_mix ~get_tok x)
          with ex -> sg_exn ex in
        let evb x = try `Bool (Expr_interpreter.value_bool !counter ?time ~get_alg:(Model.get_alg e) ~get_mix ~get_tok x)
          with ex -> sg_exn ex in
        `List
          [ `List (List.init (Model.nb_algs e) (fun k -> ev (Model.get_alg e k)));
            `List (Array.to_list (Array.map (fun (x, _) -> ev x) (Model.get_obs e)));
            `List (Array.to_list (Array.map (fun r -> ev (fst r.Primitives.rate)) (Model.get_rules e)));
            `List (List.init (Model.nb_perturbations e) (fun k ->
                     let p = Model.get_perturbation e k in
                     `List [ evb (fst p.Primitives.precondition); evb (fst p.Primitives.repeat) ])) ]
      | _ -> failwith "unknown sitegraph op"
    in
    let res =
      List.map
        (fun op ->
          let r = try `List [ do_op op ] with e -> sg_exn e in
          `List [ r; `String (Edges.lockstep_hash !g) ])
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res ]
  | `String "intset2" ->
    let rs = Random.State.make (seed_of (field "seed" req)) in
    let m = Array.make 4 Mods.IntSet.empty in
    let res =
      List.map
        (fun op ->
          match Yojson.Basic.Util.to_list op with
          | [ `String "add"; s; x ] -> m.(to_int s) <- Mods.IntSet.add (to_int x) m.(to_int s); `Null
          | [ `String "remove"; s; x ] -> m.(to_int s) <- Mods.IntSet.remove (to_int x) m.(to_int s); `Null
          | [ `String "union"; d; a; b ] -> m.(to_int d) <- Mods.IntSet.union m.(to_int a) m.(to_int b); `Null
          | [ `String "disjoint_union"; d; a; b ] ->
            (match Mods.IntSet.disjoint_union m.(to_int a) m.(to_int b) with
             | None -> `Bool false
             | Some x -> m.(to_int d) <- x; `Bool true)
          | [ `String "partition"; d1; d2; s; md; r ] ->
            let md = to_int md and r = to_int r in
            let a, b = Mods.IntSet.partition (fun x -> x mod md = r) m.(to_int s) in
            m.(to_int d1) <- a; m.(to_int d2) <- b; `Null
          | [ `String "filter"; d; s; md; r ] ->
            let md = to_int md and r = to_int r in
            m.(to_int d) <- Mods.IntSet.filter (fun x -> x mod md = r) m.(to_int s); `Null
          | [ `String "split"; d1; d2; s; x ] ->
            let a, b, c = Mods.IntSet.split (to_int x) m.(to_int s) in
            m.(to_int d1) <- a; m.(to_int d2) <- c; `Bool b
          | [ `String "random"; s ] -> j_int_opt (Mods.IntSet.random rs m.(to_int s))
          | [ `String "shape"; s ] -> intset_shape m.(to_int s)
          | _ -> failwith "unknown intset2 op")
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res; "rng", `String (Lockstep.rng_fingerprint rs) ]
  | _ -> failwith "unknown cmd"

let () =
  try
    while true do
      let line = input_line stdin in
      let resp =
        try handle (Yojson.Basic.from_string line)
        with e -> `Assoc [ "error", `String (Printexc.to_string e) ]
      in
      print_string (Yojson.Basic.to_string resp);
      print_newline ()
    done
  with End_of_file -> ()
