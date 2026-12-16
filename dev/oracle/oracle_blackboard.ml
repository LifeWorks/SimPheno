(* Phase 7 oracle (agent blackboard): Blackboard_generation.Preblackboard
   (PB) and Blackboard.Blackboard (B).

   One JSON request per line on stdin, one JSON answer per line on stdout.

   {"cmd":"bb", "trace": FILE (the model), "dir": DIR (output directory of
    the KaSim-mode parameter, must exist), "steps": [STRING, ...]
    (Trace.step_of_string texts, the pretrace given to B.import),
    "mode": "weak"|"strong"|"causal"|"none", "cache_size": null|N,
    "heuristic": null|"weak"|"strong"|"causal", "ops": [OP, ...]}

   The parameter is built as oracle_kastor builds it, then its compression
   mode is set to MODE and its debugging channel and step logger are one
   logger on a Format buffer. Answer:
   {"pre": {"print", "n_events", "n_predicates", "columns": [[N, [[EID,
            SEID, PV, PV], ...]], ...], "mandatory": [[[EID...], INFO], ...],
            "fict", "levels": [L...], "side_effects": [[[ID, NAME, SITE],
            ...], ...], "events": [STEP...], "errors"}   (PB.init, add_step
            or add_step_up_to_iso on every step, finalize, then the PB
            interface; nothing added in mode "none")
    "import": {"print": TEXT (print_blackboard), "errors", "out": TEXT}
            (B.import on the steps)
    "ops": [{"r": RESULT, "out": TEXT}, ...]   (OUT = what the op printed)
    "errors": Exception.to_json at the end}
   or the same with "exn": Printexc.to_string e where an exception escapes.

   Values are built and read through mirror types of the (abstract) PB/B
   types (Obj.magic; same constructor order, same representation).
   PV: "Defined"|"Undefined"|"Present"|"Free"|"Bound"|"Unknown"|["Counter",I]|
       ["PointerToAgent",I]|["InternalStateIs",I]|["BoundTo",P,A,N,S]|
       ["BoundToType",N,S]
   CV: ["State",PV]|["Counter",I]|["Pointer",I]|["Bool",null|B]
   ECA: [PID, SEID]
   ADDR: ["NUECL",PID,LVL]|["NUEC",PID]|["Next",PID,SEID]|["After",PID,SEID]|
         ["Before",PID,SEID]|["Prev",PID,SEID]|["NUE"]|["NUEL",LVL]|
         ["Exist",PID,SEID]|["Keep",EID]          (LVL = Priority weight 0..6)
   OP: ["get",ADDR] ["set",ADDR,CV] ["refine",ADDR,CV] ["overwrite",ADDR,CV]
       ["dec",ADDR] ["branch"] ["reset"] ["reset_init"] ["is_selected",EID]
       ["case_list",EID] ["up",PID,SEID] ["down",PID,SEID]
       ["exist_case",PID,SEID] ["static",PID,SEID] ["boundary",PID,SEID]
       ["translate"] ["maximal"] ["cut",[EID...]] ["print"] ["print_stack"]
       ["print_eca",PID,SEID] ["level",EID] ["nue_pid",PID]
       ["nue_pid_level",PID,LVL] ["first",PID] ["last",PID] ["depth"]
       ["forced"] ["side_effect",EID] ["event",EID] ["nue"] ["pvcv",CV]
       ["xls",PREFIX,I,J] (RESULT: the file's content) *)

module U = Utilities
module B = U.S.PH.B
module PB = B.PB
module H = PB.CI.Po.K.H

let field = Yojson.Basic.Util.member

type pv =
  | Counter of int
  | Pointer_to_agent of int
  | Internal_state_is of int
  | Defined
  | Undefined
  | Present
  | Free
  | Bound
  | Bound_to of int * int * int * int
  | Bound_to_type of int * int
  | Unknown

type cv =
  | CState of pv
  | CCounter of int
  | CPointer of int
  | CBoolean of bool option

type eca = { pid: int; seid: int }

type ca =
  | N_unresolved_events_in_column_at_level of int * Priority.level
  | N_unresolved_events_in_column of int
  | Pointer_to_next of eca
  | Value_after of eca
  | Value_before of eca
  | Pointer_to_previous of eca
  | N_unresolved_events
  | N_unresolved_events_at_level of Priority.level
  | Exist of eca
  | Keep_event of int

let pv_of_pb (x : PB.predicate_value) : pv = Obj.magic x
let pb_of_pv (x : pv) : PB.predicate_value = Obj.magic x
let cv_of_b (x : B.case_value) : cv = Obj.magic x
let b_of_cv (x : cv) : B.case_value = Obj.magic x
let eca_of_b (x : B.event_case_address) : eca = Obj.magic x
let b_of_eca (x : eca) : B.event_case_address = Obj.magic x
let b_of_ca (x : ca) : B.case_address = Obj.magic x

let pv_json = function
  | Counter i -> `List [ `String "Counter"; `Int i ]
  | Pointer_to_agent i -> `List [ `String "PointerToAgent"; `Int i ]
  | Internal_state_is i -> `List [ `String "InternalStateIs"; `Int i ]
  | Defined -> `String "Defined"
  | Undefined -> `String "Undefined"
  | Present -> `String "Present"
  | Free -> `String "Free"
  | Bound -> `String "Bound"
  | Bound_to (a, b, c, d) ->
    `List [ `String "BoundTo"; `Int a; `Int b; `Int c; `Int d ]
  | Bound_to_type (a, b) -> `List [ `String "BoundToType"; `Int a; `Int b ]
  | Unknown -> `String "Unknown"

let pv_of_json j =
  match j with
  | `String "Defined" -> Defined
  | `String "Undefined" -> Undefined
  | `String "Present" -> Present
  | `String "Free" -> Free
  | `String "Bound" -> Bound
  | `String "Unknown" -> Unknown
  | `List [ `String "Counter"; `Int i ] -> Counter i
  | `List [ `String "PointerToAgent"; `Int i ] -> Pointer_to_agent i
  | `List [ `String "InternalStateIs"; `Int i ] -> Internal_state_is i
  | `List [ `String "BoundTo"; `Int a; `Int b; `Int c; `Int d ] ->
    Bound_to (a, b, c, d)
  | `List [ `String "BoundToType"; `Int a; `Int b ] -> Bound_to_type (a, b)
  | _ -> failwith "bad pv"

let pbv_json x = pv_json (pv_of_pb x)

let cv_json x =
  match cv_of_b x with
  | CState p -> `List [ `String "State"; pv_json p ]
  | CCounter i -> `List [ `String "Counter"; `Int i ]
  | CPointer i -> `List [ `String "Pointer"; `Int i ]
  | CBoolean b ->
    `List [ `String "Bool"; (match b with None -> `Null | Some b -> `Bool b) ]

let cv_of_json j =
  b_of_cv
    (match j with
    | `List [ `String "State"; p ] -> CState (pv_of_json p)
    | `List [ `String "Counter"; `Int i ] -> CCounter i
    | `List [ `String "Pointer"; `Int i ] -> CPointer i
    | `List [ `String "Bool"; `Null ] -> CBoolean None
    | `List [ `String "Bool"; `Bool b ] -> CBoolean (Some b)
    | _ -> failwith "bad cv")

let level_of_int = function
  | 0 -> Priority.highest
  | 1 -> Priority.high
  | 2 -> Priority.above_average
  | 3 -> Priority.average
  | 4 -> Priority.bellow_average
  | 5 -> Priority.low
  | _ -> Priority.lowest

let ca_of_json j =
  b_of_ca
    (match j with
    | `List [ `String "NUECL"; `Int p; `Int l ] ->
      N_unresolved_events_in_column_at_level (p, level_of_int l)
    | `List [ `String "NUEC"; `Int p ] -> N_unresolved_events_in_column p
    | `List [ `String "Next"; `Int p; `Int s ] -> Pointer_to_next { pid = p; seid = s }
    | `List [ `String "After"; `Int p; `Int s ] -> Value_after { pid = p; seid = s }
    | `List [ `String "Before"; `Int p; `Int s ] -> Value_before { pid = p; seid = s }
    | `List [ `String "Prev"; `Int p; `Int s ] ->
      Pointer_to_previous { pid = p; seid = s }
    | `List [ `String "NUE" ] -> N_unresolved_events
    | `List [ `String "NUEL"; `Int l ] -> N_unresolved_events_at_level (level_of_int l)
    | `List [ `String "Exist"; `Int p; `Int s ] -> Exist { pid = p; seid = s }
    | `List [ `String "Keep"; `Int e ] -> Keep_event e
    | _ -> failwith "bad addr")

let eca_json x =
  let e = eca_of_b x in
  `List [ `Int e.pid; `Int e.seid ]

let ob = function None -> `Null | Some b -> `Bool b
let oi = function None -> `Null | Some i -> `Int i

let info_json = function
  | None -> `Null
  | Some i ->
    `List
      [
        `Int i.Trace.Simulation_info.story_id;
        `Int i.Trace.Simulation_info.story_event;
        `String (Printf.sprintf "%Lx" (Int64.bits_of_float i.Trace.Simulation_info.story_time));
      ]

let side_json l =
  `List
    (List.map
       (fun ((id, name), site) -> `List [ `Int id; `Int name; `Int site ])
       l)

let bb req =
  let file = Yojson.Basic.Util.to_string (field "trace" req) in
  let dir = Yojson.Basic.Util.to_string (field "dir" req) in
  let () = Kappa_files.set_dir dir in
  let env, _ =
    Trace.fold_trace_file (fun _env steps step -> step :: steps) (fun _ -> []) file
  in
  let steps =
    match field "steps" req with
    | `List l ->
      List.map (fun j -> Trace.step_of_string (Yojson.Basic.Util.to_string j)) l
    | _ -> []
  in
  let handler = H.init_handler env in
  let parameter =
    H.build_parameter ~called_from:Remanent_parameters_sig.KaSim ~none:true
      ~weak:true ~strong:true ()
  in
  let parameter = H.set_log_step parameter true in
  let parameter = H.set_debugging_mode parameter false in
  let parameter = H.do_not_bound_itterations parameter in
  let parameter = H.use_bucket_sort parameter in
  let mode = Yojson.Basic.Util.to_string (field "mode" req) in
  let parameter =
    match mode with
    | "weak" -> H.set_compression_weak parameter
    | "strong" -> H.set_compression_strong parameter
    | "causal" -> { parameter with H.current_compression_mode = Some Story_json.Causal }
    | _ -> H.set_compression_none parameter
  in
  let parameter =
    match field "cache_size" req with
    | `Int n -> { parameter with H.cache_size = Some n }
    | _ -> parameter
  in
  let heuristic =
    match field "heuristic" req with
    | `String "weak" -> Some Priority.weak
    | `String "strong" -> Some Priority.strong
    | `String "causal" -> Some Priority.causal
    | _ -> None
  in
  let buf = Buffer.create 1024 in
  let fmt = Format.formatter_of_buffer buf in
  let logger = Loggers.open_logger_from_formatter fmt in
  let parameter = H.set_debugging_channel parameter logger in
  let parameter = H.set_logger parameter logger in
  let last = ref 0 in
  let out () =
    let () = Format.pp_print_flush fmt () in
    let n = Buffer.length buf in
    let s = Buffer.sub buf !last (n - !last) in
    last := n;
    `String s
  in
  let error = ref U.error_init in
  let log_info = ref (StoryProfiling.StoryStats.init_log_info ()) in
  let p = parameter and h = handler in
  let answer = ref [] in
  let add k v = answer := (k, v) :: !answer in
  let result () =
    `Assoc (List.rev (("errors", Exception_without_parameter.to_json !error) :: !answer))
  in
  try
    (* the pre-blackboard *)
    let e, l, pb = PB.init p h !log_info !error in
    let e, l, (pb, _) =
      List.fold_left
        (fun (e, l, (pb, i)) step ->
          match mode with
          | "strong" -> PB.add_step_up_to_iso p h l e step pb i
          | "weak" | "causal" -> PB.add_step p h l e step pb i
          | _ -> e, l, (pb, i))
        (e, l, (pb, PB.zero_step_id))
        steps
    in
    let e, l, pb = PB.finalize heuristic p h l e pb in
    let e, l, () = PB.print_preblackboard p h l e pb in
    let print = out () in
    let e, l, n_events = PB.n_events p h l e pb in
    let e, l, n_predicates = PB.n_predicates p h l e pb in
    let e, l, columns =
      let rec aux pid e l acc =
        if pid < 0 then
          e, l, acc
        else (
          let e, l, n = PB.n_events_per_predicate p h l e pb pid in
          let e, l, list = PB.event_list_of_predicate p h l e pb pid in
          let c =
            `List
              [
                `Int n;
                `List
                  (List.map
                     (fun (eid, seid, t, a) ->
                       `List [ `Int (PB.int_of_step_id eid); `Int seid; pbv_json t; pbv_json a ])
                     list);
              ]
          in
          aux (pid - 1) e l (c :: acc)
        )
      in
      aux (n_predicates - 1) e l []
    in
    let e, l, mandatory = PB.mandatory_events p h l e pb in
    let e, l, fict = PB.get_fictitious_observable p h l e pb in
    let levels = ref [] in
    let () =
      PB.A.iteri
        (fun _ x -> levels := `String (Priority.string_of_level x) :: !levels)
        (PB.levels pb)
    in
    let e, l, sides = PB.get_side_effect p h l e pb in
    let side_effects = ref [] in
    let () = PB.A.iteri (fun _ x -> side_effects := side_json x :: !side_effects) sides in
    let e, l, events = PB.get_pre_event p h l e pb in
    let evs = ref [] in
    let () = PB.A.iteri (fun _ x -> evs := Trace.step_to_yojson x :: !evs) events in
    let () =
      add "pre"
        (`Assoc
          [
            "print", print;
            "n_events", `Int n_events;
            "n_predicates", `Int n_predicates;
            "columns", `List columns;
            "mandatory",
            `List
              (List.map
                 (fun (l, i) -> `List [ `List (List.map (fun x -> `Int (PB.int_of_step_id x)) l); info_json i ])
                 mandatory);
            "fict", oi (Option.map PB.int_of_step_id fict);
            "levels", `List (List.rev !levels);
            "side_effects", `List (List.rev !side_effects);
            "events", `List (List.rev !evs);
            "errors", Exception_without_parameter.to_json e;
          ])
    in
    let _ = out () in
    (* the blackboard *)
    let e, l, b = B.import ?heuristic p h l e steps in
    let e, l, () = B.print_blackboard p h l e b in
    let () = add "import" (`Assoc [ "print", out (); "errors", Exception_without_parameter.to_json e ]) in
    error := e;
    log_info := l;
    let b = ref b in
    let ops = Yojson.Basic.Util.to_list (field "ops" req) in
    let eca p s = b_of_eca { pid = p; seid = s } in
    let res = ref [] in
    let run op =
      let r =
        match op with
        | `List [ `String "get"; a ] ->
          let e, l, v = B.get p h !log_info !error (ca_of_json a) !b in
          error := e; log_info := l; cv_json v
        | `List [ `String "set"; a; v ] ->
          let e, l, bb = B.set p h !log_info !error (ca_of_json a) (cv_of_json v) !b in
          error := e; log_info := l; b := bb; `Null
        | `List [ `String "refine"; a; v ] ->
          let e, l, (bb, r) = B.refine p h !log_info !error (ca_of_json a) (cv_of_json v) !b in
          error := e; log_info := l; b := bb;
          `String
            (if B.is_failed r then "Fail" else if B.is_succeeded r then "Success" else "Ignore")
        | `List [ `String "overwrite"; a; v ] ->
          let e, l, bb = B.overwrite p h !log_info !error (ca_of_json a) (cv_of_json v) !b in
          error := e; log_info := l; b := bb; `Null
        | `List [ `String "dec"; a ] ->
          let e, l, bb = B.dec p h !log_info !error (ca_of_json a) !b in
          error := e; log_info := l; b := bb; `Null
        | `List [ `String "branch" ] ->
          let e, l, bb = B.branch p h !log_info !error !b in
          error := e; log_info := l; b := bb; `Null
        | `List [ `String "reset" ] ->
          let e, l, bb = B.reset_last_branching p h !log_info !error !b in
          error := e; log_info := l; b := bb; `Null
        | `List [ `String "reset_init" ] ->
          let e, l, bb = B.reset_init p h !log_info !error !b in
          error := e; log_info := l; b := bb; `Null
        | `List [ `String "is_selected"; `Int i ] ->
          let e, l, r = B.is_selected_event p h !log_info !error (PB.step_id_of_int i) !b in
          error := e; log_info := l; ob r
        | `List [ `String "case_list"; `Int i ] ->
          let e, l, r = B.case_list_of_eid p h !log_info !error !b (PB.step_id_of_int i) in
          error := e; log_info := l; `List (List.map eca_json r)
        | `List [ `String "up"; `Int x; `Int y ] ->
          let e, l, r = B.follow_pointer_up p h !log_info !error !b (eca x y) in
          error := e; log_info := l; eca_json r
        | `List [ `String "down"; `Int x; `Int y ] ->
          let e, l, r = B.follow_pointer_down p h !log_info !error !b (eca x y) in
          error := e; log_info := l; eca_json r
        | `List [ `String "exist_case"; `Int x; `Int y ] ->
          let e, l, r = B.exist_case p h !log_info !error !b (eca x y) in
          error := e; log_info := l; ob r
        | `List [ `String "static"; `Int x; `Int y ] ->
          let e, l, (s, eid, t, a) = B.get_static p h !log_info !error !b (eca x y) in
          error := e; log_info := l; `List [ `Int (PB.int_of_step_short_id s); `Int (PB.int_of_step_id eid); pbv_json t; pbv_json a ]
        | `List [ `String "boundary"; `Int x; `Int y ] ->
          let e, l, r = B.is_boundary p h !log_info !error !b (eca x y) in
          error := e; log_info := l; `Bool r
        | `List [ `String "translate" ] ->
          let e, l, r = B.translate_blackboard p h !log_info !error !b in
          error := e; log_info := l;
          `List (List.map (fun (s, se) -> `List [ Trace.step_to_yojson s; side_json se ]) r)
        | `List [ `String "maximal" ] ->
          let e, l, r = B.is_maximal_solution p h !log_info !error !b in
          error := e; log_info := l; `Bool r
        | `List [ `String "cut"; `List li ] ->
          let li = List.map (fun x -> PB.step_id_of_int (Yojson.Basic.Util.to_int x)) li in
          let e, l, (bb, r) = B.cut p h !log_info !error !b li in
          error := e; log_info := l; b := bb; `List (List.map (fun x -> `Int (PB.int_of_step_id x)) r)
        | `List [ `String "print" ] ->
          let e, l, () = B.print_blackboard p h !log_info !error !b in
          error := e; log_info := l; `Null
        | `List [ `String "print_stack" ] ->
          let e, l, () = B.print_stack p h !log_info !error !b in
          error := e; log_info := l; `Null
        | `List [ `String "print_eca"; `Int x; `Int y ] ->
          let e, l, () = B.print_event_case_address p h !log_info !error !b (eca x y) in
          error := e; log_info := l; `Null
        | `List [ `String "level"; `Int i ] ->
          let e, l, r = B.level_of_event p h !log_info !error !b (PB.step_id_of_int i) in
          error := e; log_info := l; `String (Priority.string_of_level r)
        | `List [ `String "nue_pid"; `Int i ] -> `Int (B.get_n_unresolved_events_of_pid !b i)
        | `List [ `String "nue_pid_level"; `Int i; `Int lv ] ->
          `Int (B.get_n_unresolved_events_of_pid_by_level !b i (level_of_int lv))
        | `List [ `String "first"; `Int i ] -> oi (Option.map PB.int_of_step_short_id (B.get_first_linked_event !b i))
        | `List [ `String "last"; `Int i ] -> oi (Option.map PB.int_of_step_short_id (B.get_last_linked_event !b i))
        | `List [ `String "depth" ] -> `Int (B.get_stack_depth !b)
        | `List [ `String "forced" ] ->
          `List
            (List.map
               (fun (l, i) -> `List [ `List (List.map (fun x -> `Int (PB.int_of_step_id x)) l); info_json i ])
               (B.forced_events !b))
        | `List [ `String "side_effect"; `Int i ] -> side_json (B.side_effect_of_event !b (PB.step_id_of_int i))
        | `List [ `String "event"; `Int i ] -> Trace.step_to_yojson (B.get_event !b (PB.step_id_of_int i))
        | `List [ `String "nue" ] -> `Int (B.get_n_unresolved_events !b)
        | `List [ `String "pvcv"; v ] ->
          let e, l, r = B.predicate_value_of_case_value p h !log_info !error (cv_of_json v) in
          error := e; log_info := l; pbv_json r
        | `List [ `String "xls"; `String prefix; `Int i; `Int j ] ->
          let e, l, () = B.export_blackboard_to_xls p h !log_info !error prefix i j !b in
          error := e; log_info := l;
          let f = Kappa_files.path (prefix ^ "_" ^ string_of_int i ^ "_" ^ string_of_int j ^ ".sxw") in
          let ic = open_in_bin f in
          let s = really_input_string ic (in_channel_length ic) in
          close_in ic;
          `String s
        | _ -> failwith "bad op"
      in
      res := `Assoc [ "r", r; "out", out () ] :: !res
    in
    let () =
      try List.iter run ops
      with exn ->
        add "ops" (`List (List.rev !res));
        raise exn
    in
    add "ops" (`List (List.rev !res));
    result ()
  with exn ->
    add "exn" (`String (Printexc.to_string exn));
    result ()

(* {"cmd":"stories", "trace", "dir", "per_stage": N} -> {"stories": [[STEP
   (string_of_step text), ...], ...]}: the trace through remove_events_after_last_obs,
   split_init, make_unambiguous, then the causal prefix of every observable
   hit (as oracle_kastor's obs_prefixes), then cut, then
   remove_pseudo_inverse_events; the first N traces of each of the last
   three stages (duplicates removed). *)
let stories req =
  let file = Yojson.Basic.Util.to_string (field "trace" req) in
  let dir = Yojson.Basic.Util.to_string (field "dir" req) in
  let per_stage = Yojson.Basic.Util.to_int (field "per_stage" req) in
  let () = Kappa_files.set_dir dir in
  let env, steps =
    Trace.fold_trace_file (fun _env steps step -> step :: steps) (fun _ -> []) file
  in
  let steps = List.rev steps in
  let handler = H.init_handler env in
  let parameter =
    H.build_parameter ~called_from:Remanent_parameters_sig.KaSim ~none:true
      ~weak:true ~strong:true ()
  in
  let parameter = H.set_log_step parameter true in
  let parameter = H.set_debugging_mode parameter false in
  let parameter = H.do_not_bound_itterations parameter in
  let parameter = H.use_bucket_sort parameter in
  let parameter = H.set_compression_none parameter in
  let buf = Buffer.create 1024 in
  let logger = Loggers.open_logger_from_formatter (Format.formatter_of_buffer buf) in
  let parameter = H.set_debugging_channel parameter logger in
  let parameter = H.set_logger parameter logger in
  let p = parameter and h = handler in
  let error = ref U.error_init in
  let log_info = ref (StoryProfiling.StoryStats.init_log_info ()) in
  let lift f t =
    let e, l, t = f p h !log_info !error t in
    error := e;
    log_info := l;
    t
  in
  let t = U.trace_of_pretrace steps in
  let t = lift (fun p h l e t -> U.remove_events_after_last_obs p h l e t) t in
  let t = lift (fun p h l e t -> U.split_init p h l e t) t in
  let t = lift (fun p h l e t -> U.make_unambiguous p h l e t) t in
  let e, l, blackboard = U.convert_trace_into_musical_notation p h !log_info !error t in
  let e, l, list = U.extract_observable_hits_from_musical_notation p h l e blackboard in
  let grid = U.convert_trace_into_grid t h in
  let e, l, enriched_grid =
    U.enrich_grid_with_transitive_past_of_each_node_without_a_progress_bar p h l e grid
  in
  let e, l, prefixes =
    List.fold_left
      (fun (e, l, acc) hit ->
        let e, l, t =
          U.causal_prefix_of_an_observable_hit p h l e "oracle" blackboard enriched_grid hit
        in
        e, l, t :: acc)
      (e, l, []) (List.rev list)
  in
  error := e;
  log_info := l;
  let rec take n = function
    | [] -> []
    | _ when n <= 0 -> []
    | a :: q -> a :: take (n - 1) q
  in
  let prefixes = take per_stage (List.rev prefixes) in
  let cut = List.map (lift (fun p h l e t -> U.cut p h l e t)) prefixes in
  let pi = List.map (lift (fun p h l e t -> U.remove_pseudo_inverse_events p h l e t)) cut in
  let all = ref [] in
  List.iter
    (fun t ->
      let s = List.map (fun s -> `String (Trace.string_of_step s)) (U.get_pretrace_of_trace t) in
      if not (List.mem s !all) then all := s :: !all)
    (prefixes @ cut @ pi);
  `Assoc [ "stories", `List (List.map (fun l -> `List l) (List.rev !all)) ]

let () =
  Printexc.record_backtrace true;
  try
    while true do
      let line = input_line stdin in
      let answer =
        try
          let req = Yojson.Basic.from_string line in
          match field "cmd" req with
          | `String "bb" -> bb req
          | `String "stories" -> stories req
          | _ -> `Assoc [ "error", `String "unknown cmd" ]
        with e ->
          let bt = Printexc.get_backtrace () in
          `Assoc [ "error", `String (Printexc.to_string e); "backtrace", `String bt ]
      in
      print_string (Yojson.Basic.to_string answer);
      print_newline ()
    done
  with End_of_file -> ()
