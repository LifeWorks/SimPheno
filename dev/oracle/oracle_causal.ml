(* Phase 7 oracle (agent causal): Graph_closure, Causal (cut, closure,
   enrichment, printers), Dag (canonical forms, story tables).

   One JSON request per line on stdin, one JSON answer per line on stdout.
   Floats are given as the 16 hex digits of their bits.

   {"cmd":"closure", "dir": DIR, "prec": [[I, [P, ...]], ...], "obs": [I, ...],
    "config": {"do_tick": B, "keep_all_nodes": B, "cut_transitive_path": B,
               "algo": "bottom_up"|"top_down"|"check"},
    "stop_after": N}
     -> {"closure": [[...], ...], "order": "inc"|"dec", "lists": [[...], ...]
         (get_list_in_increasing_order_with_last_event of every index),
         "delta1": [[...]], "delta2": [[...]] (closure_top_down with delta 1, 2),
         "reduction": [[I, [P, ...]], ...],
         "fold": {"visited": [[I, [...]], ...], "stopped": B}
         (closure_bottom_up_with_fold, Collect_traces event, stopping after N
         visits when N > 0),
         "out": STDOUT, "err": STDERR, "errors": Exception.to_json}
     or {"exn": TEXT, "out": .., "err": ..}.
   {"cmd":"stories", "trace": FILE, "dir": DIR, "mode": "causal"|"weak"|"strong",
    "max": N, "stop_after": K}
     the causal past of each observable (Utilities fold, after
     remove_events_after_last_obs, split_init, make_unambiguous), the first N,
     then (weak/strong) cut + weak compression of each (+ strong compression
     of each weak story in strong mode, as KaStor does): for every story,
       {"steps": [STEP, ...] (Trace.string_of_step texts), "info": [[ID, TIME, EVENT], ...],
        "grid": {"flow", "pid_to_init", "obs", "init_tbl", "init_to_eidmax"}
                (Hashtbl.iter orders, as oracle_cflow1),
        "cut": CONFIG, "cut_noreduc": CONFIG,
        "small": ENRICHED, "big": ENRICHED, "top": ENRICHED (config_small_graph,
                config_big_graph_without_progress_bar, and a Top_down config),
        "stat": print_stat text of "small", "debug": debug_print_grid text,
        "fold": {"visited": .., "stopped": ..} (fold_over_causal_past_of_obs,
                config_big_graph_without_progress_bar, stop after K)}
     with CONFIG = {"events_kind": [[E, KIND], ...], "prec_1": [[E, [..]], ...],
     "conflict": ..} and ENRICHED = {"config", "prec_star", "order", "depth",
     "depth_of_event", "size"}. Then
       "cmp": signs of Dag.compare_canonic for every pair i<j,
       "tables": for "bucket" and "list" (use_bucket_sort / use_fusion_sort):
          add_story of every story, then of every story again in reverse
          order (info ids shifted by 1000): {"count": N after the adds,
          "sorted": [[TRACE_LEN, [ID, ...]], ...] (sort_list after hash_list),
          "fold": [[TRACE_LEN, [ID, ...]], ...] (fold_table after hash_list),
          "count2": N}
       "pretty": for each format in ["dot"; "html"; "json"]: pretty_print of
          the sorted bucket table in DIR/pp_<format>/ (compression type =
          mode, or "" for causal; label "Weakly"/"Strongly"/""):
          {"out": .., "err": ..}; the files are compared by the caller.
       "errors": Exception.to_json.
     {"exn": TEXT, "phase": "pipeline"|"story"|"dag"|"pretty"} if something
     raises. *)

module U = Utilities
module H = U.S.PH.B.PB.CI.Po.K.H
module H2 = Generic_branch_and_cut_solver.Solver.PH.B.PB.CI.Po.K.H

let field = Yojson.Basic.Util.member

let capture f =
  let () = Format.pp_print_flush Format.std_formatter () in
  let () = Format.pp_print_flush Format.err_formatter () in
  let () = flush stdout and () = flush stderr in
  let tmp_out = Filename.temp_file "oracle_causal" ".out" in
  let tmp_err = Filename.temp_file "oracle_causal" ".err" in
  let fd_out = Unix.openfile tmp_out [ Unix.O_WRONLY; Unix.O_TRUNC ] 0o600 in
  let fd_err = Unix.openfile tmp_err [ Unix.O_WRONLY; Unix.O_TRUNC ] 0o600 in
  let save_out = Unix.dup Unix.stdout and save_err = Unix.dup Unix.stderr in
  let () = Unix.dup2 fd_out Unix.stdout and () = Unix.dup2 fd_err Unix.stderr in
  let restore () =
    let () = Format.pp_print_flush Format.std_formatter () in
    let () = Format.pp_print_flush Format.err_formatter () in
    let () = flush stdout and () = flush stderr in
    let () = Unix.dup2 save_out Unix.stdout and () = Unix.dup2 save_err Unix.stderr in
    List.iter Unix.close [ fd_out; fd_err; save_out; save_err ]
  in
  let read f =
    let ic = open_in_bin f in
    let s = really_input_string ic (in_channel_length ic) in
    close_in ic;
    Sys.remove f;
    s
  in
  let r = try Ok (f ()) with e -> Error e in
  let () = restore () in
  let o = read tmp_out and e = read tmp_err in
  r, o, e

let fbits f = `String (Printf.sprintf "%016Lx" (Int64.bits_of_float f))
let ints l = `List (List.map (fun i -> `Int i) l)
let set_json s = ints (Mods.IntSet.elements s)

let map_json f m =
  `List (List.rev (Mods.IntMap.fold (fun k v l -> `List [ `Int k; f v ] :: l) m []))

let kind_json = function
  | Causal.OBS s -> `List [ `String "OBS"; `String s ]
  | Causal.EVENT (Trace.RULE i) -> `List [ `String "RULE"; `Int i ]
  | Causal.EVENT (Trace.INIT l) -> `List [ `String "INIT"; ints l ]
  | Causal.EVENT (Trace.PERT s) -> `List [ `String "PERT"; `String s ]

let quark (n, s, q) = `List [ `Int n; `Int s; `Int q ]

let tbl f t =
  let l = ref [] in
  Hashtbl.iter (fun k v -> l := f k v :: !l) t;
  `List (List.rev !l)

let grid_json grid =
  `Assoc
    [
      ( "flow",
        tbl
          (fun k att ->
            `List
              [
                quark k;
                `List
                  (List.map
                     (fun a ->
                       `List
                         [ `Int a.Causal.causal_impact; `Int a.Causal.eid; kind_json a.Causal.kind ])
                     att);
              ])
          grid.Causal.flow );
      "pid_to_init", tbl (fun k v -> `List [ quark k; `Int v ]) grid.Causal.pid_to_init;
      "obs", ints grid.Causal.obs;
      "init_tbl", tbl (fun k v -> `List [ `Int k; set_json v ]) grid.Causal.init_tbl;
      "init_to_eidmax", tbl (fun k v -> `List [ `Int k; `Int v ]) grid.Causal.init_to_eidmax;
    ]

let config_json c =
  `Assoc
    [
      "events_kind", map_json kind_json c.Causal.events_kind;
      "prec_1", map_json set_json c.Causal.prec_1;
      "conflict", map_json set_json c.Causal.conflict;
    ]

let order_json = function
  | Graph_closure.Increasing_with_last_event -> `String "inc"
  | Graph_closure.Decreasing_without_last_event -> `String "dec"

let array_json a = `List (Array.to_list (Array.map ints a))

let enriched_json e =
  `Assoc
    [
      "config", config_json e.Causal.config;
      "prec_star", array_json (fst e.Causal.prec_star);
      "order", order_json (snd e.Causal.prec_star);
      "depth", `Int e.Causal.depth;
      "depth_of_event", map_json (fun i -> `Int i) e.Causal.depth_of_event;
      "size", `Int e.Causal.size;
    ]

let parameter () =
  let p =
    H.build_parameter ~called_from:Remanent_parameters_sig.KaSim ~none:true
      ~weak:true ~strong:true ()
  in
  let p = H.set_log_step p false in
  let p = H.set_debugging_mode p false in
  let p = H.do_not_bound_itterations p in
  let p = H.use_bucket_sort p in
  let p = H.set_compression_none p in
  p

let parameter2 () =
  let p =
    H2.build_parameter ~called_from:Remanent_parameters_sig.KaSim ~none:true
      ~weak:true ~strong:true ()
  in
  let p = H2.set_log_step p false in
  let p = H2.set_debugging_mode p false in
  let p = H2.do_not_bound_itterations p in
  let p = H2.use_bucket_sort p in
  let p = H2.set_compression_none p in
  p

let to_bool j = Yojson.Basic.Util.to_bool j
let to_int j = Yojson.Basic.Util.to_int j

let config_of_json j =
  let algo =
    match Yojson.Basic.Util.to_string (field "algo" j) with
    | "bottom_up" -> Graph_closure.Bottom_up
    | "top_down" -> Graph_closure.Top_down
    | "check" -> Graph_closure.Check
    | s -> failwith ("algo " ^ s)
  in
  {
    Graph_closure.do_tick = to_bool (field "do_tick" j);
    Graph_closure.keep_all_nodes = to_bool (field "keep_all_nodes" j);
    Graph_closure.cut_transitive_path = to_bool (field "cut_transitive_path" j);
    Graph_closure.stat_trans_closure_for_big_graphs = true;
    Graph_closure.max_index = 300;
    Graph_closure.algo;
  }

let fold_collect stop_after =
  let f _p _h log_info error succ pred_star (n, acc) =
    let acc = `List [ `Int succ; ints pred_star ] :: acc in
    if stop_after > 0 && n + 1 >= stop_after then
      error, log_info, Stop.stop (n + 1, acc)
    else
      error, log_info, Stop.success (n + 1, acc)
  in
  f

let fold_json =
  Stop.success_or_stop
    (fun (_, _, (_, acc)) -> `Assoc [ "visited", `List (List.rev acc); "stopped", `Bool false ])
    (fun (_, _, (_, acc)) -> `Assoc [ "visited", `List (List.rev acc); "stopped", `Bool true ])

let fold_errors x = Stop.success_or_stop (fun (e, l, _) -> e, l) (fun (e, l, _) -> e, l) x

let closure req =
  let dir = Yojson.Basic.Util.to_string (field "dir" req) in
  let () = Kappa_files.set_dir dir in
  let parameter = H.get_kasa_parameters (parameter ()) in
  let prec =
    List.fold_left
      (fun m j ->
        match j with
        | `List [ `Int i; `List l ] ->
          Mods.IntMap.add i
            (List.fold_left
               (fun s j -> Mods.IntSet.add (to_int j) s)
               Mods.IntSet.empty l)
            m
        | _ -> failwith "prec")
      Mods.IntMap.empty
      (Yojson.Basic.Util.to_list (field "prec" req))
  in
  let obs =
    List.fold_left
      (fun s j -> Mods.IntSet.add (to_int j) s)
      Mods.IntSet.empty
      (Yojson.Basic.Util.to_list (field "obs" req))
  in
  let is_obs i = Mods.IntSet.mem i obs in
  let config = config_of_json (field "config" req) in
  let stop_after = to_int (field "stop_after" req) in
  let error = ref U.error_init in
  let log_info = ref (StoryProfiling.StoryStats.init_log_info ()) in
  let r, out, err =
    capture (fun () ->
        let e, l, (a, order) =
          Graph_closure.closure parameter () !log_info !error
            (Some StoryProfiling.Transitive_closure) config prec is_obs
        in
        error := e;
        log_info := l;
        let lists =
          `List
            (List.init (Array.length a) (fun i ->
                 ints (Graph_closure.get_list_in_increasing_order_with_last_event i (a, order))))
        in
        let e, l, (d1, _) =
          Graph_closure.closure_top_down parameter () !log_info !error None config prec is_obs 1
        in
        let e, l, (d2, _) =
          Graph_closure.closure_top_down parameter () l e None config prec is_obs 2
        in
        let e, l, red = Graph_closure.reduction parameter () l e prec in
        let output =
          Graph_closure.closure_bottom_up_with_fold parameter () l e
            (Some StoryProfiling.Collect_traces) config prec is_obs
            (fold_collect stop_after) (0, [])
        in
        let e, l = fold_errors output in
        error := e;
        log_info := l;
        [
          "closure", array_json a;
          "order", order_json order;
          "lists", lists;
          "delta1", array_json d1;
          "delta2", array_json d2;
          "reduction", map_json set_json red;
          "fold", fold_json output;
        ])
  in
  match r with
  | Ok l ->
    `Assoc
      (l
      @ [
          "out", `String out;
          "err", `String err;
          "errors", Exception_without_parameter.to_json !error;
        ])
  | Error e ->
    `Assoc [ "exn", `String (Printexc.to_string e); "out", `String out; "err", `String err ]

let info_json l =
  `List
    (List.map
       (fun i ->
         `List
           [
             `Int i.Trace.Simulation_info.story_id;
             fbits i.Trace.Simulation_info.story_time;
             `Int i.Trace.Simulation_info.story_event;
           ])
       l)

let phase = ref ""

let stories req =
  let () = phase := "pipeline" in
  let file = Yojson.Basic.Util.to_string (field "trace" req) in
  let dir = Yojson.Basic.Util.to_string (field "dir" req) in
  let mode = Yojson.Basic.Util.to_string (field "mode" req) in
  let max = to_int (field "max" req) in
  let stop_after = to_int (field "stop_after" req) in
  let () = Kappa_files.set_dir dir in
  let parameter = parameter () in
  let kasa = H.get_kasa_parameters parameter in
  let env, steps =
    Trace.fold_trace_file (fun _env steps step -> step :: steps) (fun _ -> []) file
  in
  let steps = List.rev steps in
  let handler = H.init_handler env in
  let handler0 = handler in
  let error = ref U.error_init in
  let log_info = ref (StoryProfiling.StoryStats.init_log_info ()) in
  let lift f x =
    let e, l, y = f parameter handler !log_info !error x in
    error := e;
    log_info := l;
    y
  in
  let pipeline () =
  let t = U.trace_of_pretrace steps in
  let t = lift (fun p h l e t -> U.remove_events_after_last_obs p h l e t) t in
  let t = lift (fun p h l e t -> U.split_init p h l e t) t in
  let t = lift (fun p h l e t -> U.make_unambiguous p h l e t) t in
  let prefixes =
    lift
      (fun p h l e t ->
        let e, l, out =
          U.fold_over_the_causal_past_of_observables_with_a_progress_bar p h l e
            (fun _ -> false)
            (fun _ -> false)
            1
            (fun _p ?shall_we_compute:_ ?shall_we_compute_profiling_information:_
                 ?print_if_zero:_ _h l e trace info (n, acc) ->
              if n >= max then
                e, l, Stop.stop (n, acc)
              else
                e, l, Stop.success (n + 1, (trace, info) :: acc))
            t (0, [])
        in
        Stop.success_or_stop
          (fun (_, acc) -> e, l, List.rev acc)
          (fun ((_, acc), _) -> e, l, List.rev acc)
          out)
      t
  in
  let stories =
    match mode with
    | "causal" -> prefixes
    | "weak" | "strong" ->
      List.concat_map
        (fun (t, info) ->
          let t = lift (fun p h l e t -> U.cut p h l e t) t in
          let l = lift (fun p h l e t -> U.weakly_compress p h l e t) t in
          let l =
            if mode = "weak" then
              l
            else
              List.concat_map
                (fun t -> lift (fun p h l e t -> U.strongly_compress p h l e t) t)
                l
          in
          List.map (fun t -> t, info) l)
        prefixes
    | s -> failwith ("mode " ^ s)
  in
  stories
  in
  let stories =
    match capture pipeline with
    | Ok s, _, _ -> s
    | Error e, _, _ -> raise e
  in
  let top =
    {
      Graph_closure.config_small_graph with
      Graph_closure.algo = Graph_closure.Top_down;
    }
  in
  let story_json (t, info) =
    let () = phase := "story" in
    let grid = U.convert_trace_into_grid t handler in
    let e, l, cut =
      Causal.cut kasa handler !log_info !error (Hashtbl.fold (fun k _ l -> k :: l) grid.Causal.flow []) grid
    in
    let e, l, cut_noreduc =
      Causal.cut ~with_reduction:false kasa handler l e
        (Hashtbl.fold (fun k _ l -> k :: l) grid.Causal.flow [])
        grid
    in
    let e, l, small = Causal.enrich_grid kasa handler l e Graph_closure.config_small_graph grid in
    let e, l, big =
      Causal.enrich_grid kasa handler l e Graph_closure.config_big_graph_without_progress_bar grid
    in
    let e, l, topg = Causal.enrich_grid kasa handler l e top grid in
    let output =
      Causal.fold_over_causal_past_of_obs kasa handler l e
        Graph_closure.config_big_graph_without_progress_bar grid
        (fold_collect stop_after) (0, [])
    in
    let e, l = fold_errors output in
    error := e;
    log_info := l;
    `Assoc
      [
        "steps", `List (List.map (fun s -> `String (Trace.string_of_step s)) (U.get_pretrace_of_trace t));
        "info", info_json info;
        "grid", grid_json grid;
        "cut", config_json cut;
        "cut_noreduc", config_json cut_noreduc;
        "small", enriched_json small;
        "big", enriched_json big;
        "top", enriched_json topg;
        "stat", `String (Format.asprintf "%a" (fun f -> Causal.print_stat f () ()) small);
        "debug", `String (Format.asprintf "%a" Causal.debug_print_grid grid);
        "fold", fold_json output;
      ]
  in
  let stories_json = List.map story_json stories in
  let () = phase := "dag" in
  let parameter = parameter2 () in
  let handler = H2.init_handler env in
  let grids = List.map (fun (t, info) -> U.convert_trace_into_grid t handler0, t, info) stories in
  let canon =
    Array.of_list
      (List.map
         (fun (grid, _, _) ->
           let e, l, g = Dag.graph_of_grid parameter handler !log_info !error grid in
           let e, l, c = Dag.canonicalize parameter handler l e g in
           error := e;
           log_info := l;
           c)
         grids)
  in
  let cmp = ref [] in
  let n = Array.length canon in
  for i = 0 to n - 1 do
    for j = i + 1 to n - 1 do
      cmp := `Int (compare (Dag.compare_canonic canon.(i) canon.(j)) 0) :: !cmp
    done
  done;
  let ids l = ints (List.map (fun i -> i.Trace.Simulation_info.story_id) l) in
  let shift k l =
    List.map
      (fun i ->
        {
          i with
          Trace.Simulation_info.story_id = i.Trace.Simulation_info.story_id + k;
        })
      l
  in
  let fill_table parameter =
    let e, l, table = Dag.StoryTable.init_table parameter handler !log_info !error in
    let add (e, l, table) k (grid, t, info) =
      let info =
        List.map
          (fun i -> Trace.Simulation_info.update_profiling_info l i)
          (shift k info)
      in
      Dag.StoryTable.add_story parameter handler l e grid (U.get_pretrace_of_trace t) info table
    in
    let acc = List.fold_left (fun acc x -> add acc 0 x) (e, l, table) grids in
    let acc = List.fold_left (fun acc x -> add acc 1000 x) acc (List.rev grids) in
    let e, l, table = acc in
    let count = Dag.StoryTable.count_stories table in
    let e, l, table = Dag.StoryTable.hash_list parameter handler l e table in
    let e, l, sorted = Dag.StoryTable.sort_list parameter handler l e table in
    let e, l, folded =
      Dag.StoryTable.fold_table parameter handler l e
        (fun _ _ l e t info acc -> e, l, `List [ `Int (List.length t); ids info ] :: acc)
        table []
    in
    error := e;
    log_info := l;
    ( `Assoc
        [
          "count", `Int count;
          ( "sorted",
            `List (List.map (fun (t, _, info) -> `List [ `Int (List.length t); ids info ]) sorted) );
          "fold", `List (List.rev folded);
          "count2", `Int (Dag.StoryTable.count_stories table);
        ],
      sorted )
  in
  let bucket, sorted = fill_table parameter in
  let list, _ = fill_table (H2.use_fusion_sort parameter) in
  let compression_type, label =
    match mode with
    | "weak" -> "weak", "Weakly"
    | "strong" -> "strong", "Strongly"
    | _ -> "", ""
  in
  let () = phase := "pretty" in
  let pretty =
    List.map
      (fun (name, fmt) ->
        let d = Filename.concat dir ("pp_" ^ name) in
        let () = Kappa_files.set_dir d in
        let r, out, err =
          capture (fun () ->
              let e, l =
                Causal.pretty_print ~dotFormat:fmt kasa handler !log_info !error env
                  Graph_closure.config_small_graph compression_type label sorted
              in
              error := e;
              log_info := l)
        in
        let () = Kappa_files.set_dir dir in
        ( name,
          `Assoc
            ([ "out", `String out; "err", `String err ]
            @
            match r with
            | Ok () -> []
            | Error e -> [ "exn", `String (Printexc.to_string e) ]) ))
      [ "dot", Causal.Dot; "html", Causal.Html; "json", Causal.Json ]
  in
  `Assoc
    [
      "stories", `List stories_json;
      "cmp", `List (List.rev !cmp);
      "tables", `Assoc [ "bucket", bucket; "list", list ];
      "pretty", `Assoc pretty;
      "errors", Exception_without_parameter.to_json !error;
    ]

let () =
  try
    while true do
      let line = input_line stdin in
      let answer =
        try
          let req = Yojson.Basic.from_string line in
          match Yojson.Basic.Util.member "cmd" req with
          | `String "closure" -> closure req
          | `String "stories" -> stories req
          | _ -> `Assoc [ "error", `String "unknown cmd" ]
        with e -> `Assoc [ "exn", `String (Printexc.to_string e); "phase", `String !phase; "bt", `String (Printexc.get_backtrace ()) ]
      in
      print_string (Yojson.Basic.to_string answer);
      print_newline ()
    done
  with End_of_file -> ()
