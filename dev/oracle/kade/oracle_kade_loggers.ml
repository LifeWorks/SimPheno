(* Phase 9 oracle (fork O): KaDE's loggers (core/odes/ode_loggers_sig.ml,
   ode_loggers.ml, sbml_backend.ml, lin_comb.ml) driven by operation
   sequences.

   One JSON request per line on stdin, one JSON answer per line on stdout.
   Request:
     {"backend": "Octave"|"Matlab"|"Mathematica"|"Maple"|"SBML"|"DOTNET",
      "csv_sep": STRING, "names": [STRING...], "varmap": [[INT, INT]...],
      "ops": [OP...]}
   The loggers are set up as KaDE.main sets them up for the backend: the
   main logger on a file channel, the buffer logger (an extended infinite
   buffer for SBML, the main logger otherwise) and the error logger (an
   infinite buffer for SBML and DOTNET, the main logger's Loggers.t
   otherwise). The network handler maps obs ids through "varmap" (the
   identity elsewhere), kappa instances and tokens to themselves.
   string_of_var_id i is names.(i-1) when it exists, else what
   Symmetry_interface.string_of_var_id gives without a compilation ("var(i)"
   for Octave/Matlab, "vari(t)" ("vari" in init mode) for Mathematica and
   Maple, "" otherwise).
   Variables are JSON lists ["Expr", i], ["Jacobian", i, j], ["Tinit"], ...
   (the constructor name, then its integers); expressions use
   Alg_expr.e_of_yojson (mixtures and ids are integers); corrections are
   ["Div", n], ["Mul", n] or "Nil"; encodings are constructor names.
   The operations are listed in [run_op] below.

   Answer: {"main": what the main logger's file holds, "buffer": the
   buffer logger flushed (SBML), "err": the error logger flushed (SBML,
   DOTNET), "std": what was printed on stdout/stderr, "log": the values
   returned by the queries and "EXN i: Printexc.to_string" for an
   operation i that raised (the next operations still run), "exn": null or
   the oracle's own error (a malformed request)}. *)

open Yojson.Basic.Util

let capture f =
  let () = Format.pp_print_flush Format.std_formatter () in
  let () = Format.pp_print_flush Format.err_formatter () in
  let () = flush stdout and () = flush stderr in
  let tmp_out = Filename.temp_file "oracle_kade" ".out" in
  let fd_out = Unix.openfile tmp_out [ Unix.O_WRONLY; Unix.O_TRUNC ] 0o600 in
  let save_out = Unix.dup Unix.stdout in
  let save_err = Unix.dup Unix.stderr in
  let () = Unix.dup2 fd_out Unix.stdout in
  let () = Unix.dup2 fd_out Unix.stderr in
  let restore () =
    let () = Format.pp_print_flush Format.std_formatter () in
    let () = Format.pp_print_flush Format.err_formatter () in
    let () = flush stdout and () = flush stderr in
    let () = Unix.dup2 save_out Unix.stdout in
    let () = Unix.dup2 save_err Unix.stderr in
    List.iter Unix.close [ fd_out; save_out; save_err ]
  in
  let r = try Ok (f ()) with e -> Error e in
  let () = restore () in
  let ic = open_in_bin tmp_out in
  let s = really_input_string ic (in_channel_length ic) in
  close_in ic;
  Sys.remove tmp_out;
  r, s

let encoding_of_string = function
  | "Octave" -> Loggers.Octave
  | "Matlab" -> Loggers.Matlab
  | "Mathematica" -> Loggers.Mathematica
  | "Maple" -> Loggers.Maple
  | "SBML" -> Loggers.SBML
  | "DOTNET" -> Loggers.DOTNET
  | "TXT" -> Loggers.TXT
  | "Json" -> Loggers.Json
  | "HTML" -> Loggers.HTML
  | "DOT" -> Loggers.DOT
  | s -> failwith ("oracle: encoding " ^ s)

let var_of_json j =
  let module S = Ode_loggers_sig in
  match j with
  | `List (`String c :: args) ->
    let ints = List.map to_int args in
    (match c, ints with
    | "Expr", [ i ] -> S.Expr i
    | "Init", [ i ] -> S.Init i
    | "Initbis", [ i ] -> S.Initbis i
    | "Concentration", [ i ] -> S.Concentration i
    | "Deriv", [ i ] -> S.Deriv i
    | "Obs", [ i ] -> S.Obs i
    | "Jacobian", [ i; j ] -> S.Jacobian (i, j)
    | "Jacobian_var", [ i; j ] -> S.Jacobian_var (i, j)
    | "Tinit", [] -> S.Tinit
    | "Tend", [] -> S.Tend
    | "InitialStep", [] -> S.InitialStep
    | "MaxStep", [] -> S.MaxStep
    | "RelTol", [] -> S.RelTol
    | "AbsTol", [] -> S.AbsTol
    | "Period_t_points", [] -> S.Period_t_points
    | "Rate", [ i ] -> S.Rate i
    | "Rated", [ i ] -> S.Rated i
    | "Rateun", [ i ] -> S.Rateun i
    | "Rateund", [ i ] -> S.Rateund i
    | "Stochiometric_coef", [ i; j ] -> S.Stochiometric_coef (i, j)
    | "Jacobian_stochiometric_coef", [ i; j; k ] -> S.Jacobian_stochiometric_coef (i, j, k)
    | "Jacobian_rate", [ i; j ] -> S.Jacobian_rate (i, j)
    | "Jacobian_rated", [ i; j ] -> S.Jacobian_rated (i, j)
    | "Jacobian_rateun", [ i; j ] -> S.Jacobian_rateun (i, j)
    | "Jacobian_rateund", [ i; j ] -> S.Jacobian_rateund (i, j)
    | "N_max_stoc_coef", [] -> S.N_max_stoc_coef
    | "N_rules", [] -> S.N_rules
    | "N_ode_var", [] -> S.N_ode_var
    | "N_var", [] -> S.N_var
    | "N_obs", [] -> S.N_obs
    | "N_rows", [] -> S.N_rows
    | "Tmp", [] -> S.Tmp
    | "Current_time", [] -> S.Current_time
    | "Time_scale_factor", [] -> S.Time_scale_factor
    | "NonNegative", [] -> S.NonNegative
    | _ -> failwith ("oracle: variable " ^ c))
  | _ -> failwith "oracle: variable"

let string_of_var v =
  let module S = Ode_loggers_sig in
  match v with
  | S.Expr i -> Printf.sprintf "Expr %i" i
  | S.Init i -> Printf.sprintf "Init %i" i
  | S.Initbis i -> Printf.sprintf "Initbis %i" i
  | S.Concentration i -> Printf.sprintf "Concentration %i" i
  | S.Deriv i -> Printf.sprintf "Deriv %i" i
  | S.Obs i -> Printf.sprintf "Obs %i" i
  | S.Jacobian (i, j) -> Printf.sprintf "Jacobian %i %i" i j
  | S.Jacobian_var (i, j) -> Printf.sprintf "Jacobian_var %i %i" i j
  | S.Tinit -> "Tinit"
  | S.Tend -> "Tend"
  | S.InitialStep -> "InitialStep"
  | S.MaxStep -> "MaxStep"
  | S.RelTol -> "RelTol"
  | S.AbsTol -> "AbsTol"
  | S.Period_t_points -> "Period_t_points"
  | S.Rate i -> Printf.sprintf "Rate %i" i
  | S.Rated i -> Printf.sprintf "Rated %i" i
  | S.Rateun i -> Printf.sprintf "Rateun %i" i
  | S.Rateund i -> Printf.sprintf "Rateund %i" i
  | S.Stochiometric_coef (i, j) -> Printf.sprintf "Stochiometric_coef %i %i" i j
  | S.Jacobian_stochiometric_coef (i, j, k) -> Printf.sprintf "Jacobian_stochiometric_coef %i %i %i" i j k
  | S.Jacobian_rate (i, j) -> Printf.sprintf "Jacobian_rate %i %i" i j
  | S.Jacobian_rated (i, j) -> Printf.sprintf "Jacobian_rated %i %i" i j
  | S.Jacobian_rateun (i, j) -> Printf.sprintf "Jacobian_rateun %i %i" i j
  | S.Jacobian_rateund (i, j) -> Printf.sprintf "Jacobian_rateund %i %i" i j
  | S.N_max_stoc_coef -> "N_max_stoc_coef"
  | S.N_rules -> "N_rules"
  | S.N_ode_var -> "N_ode_var"
  | S.N_var -> "N_var"
  | S.N_obs -> "N_obs"
  | S.N_rows -> "N_rows"
  | S.Tmp -> "Tmp"
  | S.Current_time -> "Current_time"
  | S.Time_scale_factor -> "Time_scale_factor"
  | S.NonNegative -> "NonNegative"

let expr_of_json j = Loc.annoted_of_yojson ~filenames:[||] (Alg_expr.e_of_yojson ~filenames:[||] to_int to_int) j

let correct_of_json = function
  | `List [ `String "Div"; `Int n ] -> Ode_loggers.Div n
  | `List [ `String "Mul"; `Int n ] -> Ode_loggers.Mul n
  | `String "Nil" -> Ode_loggers.Nil
  | _ -> failwith "oracle: correct"

let opt f = function `Null -> None | x -> Some (f x)
let enc_list j = List.map (fun x -> encoding_of_string (to_string x)) (to_list j)
let intset j = List.fold_left (fun s x -> Mods.IntSet.add (to_int x) s) Mods.IntSet.empty (to_list j)

let rate_of = function
  | "kasim" -> Remanent_parameters_sig.No_correction
  | "divide" -> Remanent_parameters_sig.Divide_by_nbr_of_autos_in_lhs
  | "biochemist" -> Remanent_parameters_sig.Biochemist
  | _ -> Remanent_parameters_sig.Common

let count_of = function "Occurrences" -> Ode_args.Occurrences | _ -> Ode_args.Embeddings

let pr_nbr n = Format.asprintf "%a" Nbr.print n

module Lin = Lin_comb.Lin

let run_request req =
  let backend = encoding_of_string (to_string (member "backend" req)) in
  let csv_sep = to_string (member "csv_sep" req) in
  let names = Array.of_list (List.map to_string (to_list (member "names" req))) in
  let varmap =
    List.fold_left
      (fun m p -> match to_list p with [ a; b ] -> Mods.IntMap.add (to_int a) (to_int b) m | _ -> m)
      Mods.IntMap.empty
      (to_list (member "varmap" req))
  in
  let handler =
    {
      Network_handler.int_of_obs = (fun s -> Mods.IntMap.find_default s s varmap);
      Network_handler.int_of_kappa_instance = (fun i -> i);
      Network_handler.int_of_token_id = (fun i -> i);
    }
  in
  let string_of_var_id ?(init_mode = false) i =
    if i >= 1 && i <= Array.length names then
      names.(i - 1)
    else (
      match backend with
      | Loggers.Mathematica | Loggers.Maple ->
        "var" ^ string_of_int i ^ if init_mode then "" else "(t)"
      | Loggers.Octave | Loggers.Matlab -> "var(" ^ string_of_int i ^ ")"
      | _ -> ""
    )
  in
  let tmp = Filename.temp_file "oracle_kade_main" ".txt" in
  let log = ref [] in
  let add s = log := `String s :: !log in
  let out_channel = open_out tmp in
  let pre_logger = Loggers.open_logger_from_channel ~mode:backend out_channel in
  let logger = Ode_loggers_sig.extend_logger ~csv_sep pre_logger in
  let logger_buffer =
    match backend with
    | Loggers.SBML -> Ode_loggers_sig.extend_logger ~csv_sep (Loggers.open_infinite_buffer ~mode:backend ())
    | _ -> logger
  in
  let logger_err =
    match backend with
    | Loggers.DOTNET | Loggers.SBML -> Loggers.open_infinite_buffer ~mode:backend ()
    | _ -> pre_logger
  in
  let svi = string_of_var_id ?init_mode:None in
  let svi_l _logger i = string_of_var_id i in
  let run_op op =
    match to_list op with
    | `String "preamble" :: [ cmd; nth; count; rr; rrr; fin; fout ] ->
      let cmd = to_string cmd in
      let command_line l = Ode_loggers_sig.fprintf l "%s" cmd in
      let reaction_rate_convention = opt (fun x -> rate_of (to_string x)) rrr in
      let filter_in = opt enc_list fin in
      Ode_loggers.print_ode_preamble logger command_line ~may_be_not_time_homogeneous:(to_bool nth)
        ~count:(count_of (to_string count)) ~rule_rate_convention:(rate_of (to_string rr)) ?reaction_rate_convention
        ~filter_in ~filter_out:(enc_list fout) ()
    | [ `String "declare_global"; v ] -> Ode_loggers.declare_global logger (var_of_json v)
    | [ `String "print_options"; jac; pos; nodevar ] ->
      let pos_l = List.map to_int (to_list pos) in
      Ode_loggers.print_options ~compute_jacobian:(to_bool jac) ~pos:(fun i -> List.mem i pos_l)
        ~nodevar:(to_int nodevar) logger
    | [ `String "license" ] -> Ode_loggers.print_license_check logger
    | [ `String "integrate"; nobs; nodevar ] -> Ode_loggers.print_integrate ~nobs:(to_int nobs) ~nodevar:(to_int nodevar) logger
    | [ `String "interpolate" ] -> Ode_loggers.print_interpolate logger
    | [ `String "dump_plots"; nobs; data_file; cmd; titles ] ->
      Ode_loggers.print_dump_plots ~nobs:(to_int nobs) ~data_file:(to_string data_file) ~command_line:(to_string cmd)
        ~titles:(List.map to_string (to_list titles)) logger
    | [ `String "initialize"; nodevar; v ] -> Ode_loggers.initialize ~nodevar:(to_int nodevar) logger (var_of_json v)
    | [ `String "associate"; pc; init_mode; comment; v; e ] ->
      let init_mode = opt to_bool init_mode in
      let comment = opt to_string comment in
      Ode_loggers.associate ~propagate_constants:(to_bool pc) ?init_mode ?comment
        (string_of_var_id ?init_mode)
        logger logger_buffer logger_err (var_of_json v) (expr_of_json e) handler
    | [ `String "increment"; init_mode; comment; v; e ] ->
      let init_mode = opt to_bool init_mode in
      let comment = opt to_string comment in
      Ode_loggers.increment ?init_mode ?comment (string_of_var_id ?init_mode) logger logger_err (var_of_json v)
        (expr_of_json e) handler
    | [ `String "nrows" ] -> Ode_loggers.associate_nrows logger
    | [ `String "assoc_t"; n ] -> Ode_loggers.associate_t logger (to_int n)
    | [ `String "init_time"; n ] -> Ode_loggers.init_time logger (to_int n)
    | [ `String "start_time"; f ] -> Ode_loggers.start_time logger (to_number f)
    | [ `String "declare_init"; comment; n ] ->
      Ode_loggers.declare_init ?comment:(opt to_string comment) logger (to_int n)
    | [ `String "nonneg"; b ] -> Ode_loggers.associate_nonnegative logger (to_bool b)
    | [ `String "time_advance" ] -> Ode_loggers.show_time_advance logger
    | [ `String "launch_main" ] -> Ode_loggers.launch_main logger
    | [ `String (("consume" | "produce") as w); v; nsp; nlhs; nocc; vr; l ] ->
      let l = List.map (fun p -> match to_list p with [ a; c ] -> var_of_json a, correct_of_json c | _ -> failwith "pair") (to_list l) in
      (if w = "consume" then Ode_loggers.consume else Ode_loggers.produce)
        logger (var_of_json v) ~nauto_in_species:(to_int nsp) ~nauto_in_lhs:(to_int nlhs) ~nocc:(to_int nocc)
        (var_of_json vr) l
    | [ `String (("consume_jac" | "produce_jac") as w); v; nsp; nlhs; nocc; vr; l; s ] ->
      let l = List.map (fun p -> match to_list p with [ a; c ] -> to_int a, correct_of_json c | _ -> failwith "pair") (to_list l) in
      (if w = "consume_jac" then Ode_loggers.consume_jac else Ode_loggers.produce_jac)
        logger (var_of_json v) ~nauto_in_species:(to_int nsp) ~nauto_in_lhs:(to_int nlhs) ~nocc:(to_int nocc)
        (var_of_json vr) l (intset s)
    | [ `String "update_token"; v; nlhs; nocc; vr; vs; l ] ->
      let l = List.map (fun p -> match to_list p with [ a; c ] -> var_of_json a, correct_of_json c | _ -> failwith "pair") (to_list l) in
      Ode_loggers.update_token logger (var_of_json v) ~nauto_in_lhs:(to_int nlhs) ~nocc:(to_int nocc) (var_of_json vr)
        (var_of_json vs) l
    | [ `String "update_token_jac"; v; nlhs; nocc; vr; vs; l; s; dm; dt ] ->
      let l = List.map (fun p -> match to_list p with [ a; c ] -> to_int a, correct_of_json c | _ -> failwith "pair") (to_list l) in
      Ode_loggers.update_token_jac logger (var_of_json v) ~nauto_in_lhs:(to_int nlhs) ~nocc:(to_int nocc)
        (var_of_json vr) (var_of_json vs) l (intset s) ~dep_mixture:(intset dm) ~dep_token:(intset dt)
    | [ `String "newline" ] -> Ode_loggers.print_newline logger
    | [ `String "comment"; bl; fin; fout; s ] ->
      Ode_loggers.print_comment ?breakline:(opt to_bool bl) logger ~filter_in:(opt enc_list fin)
        ~filter_out:(enc_list fout) (to_string s)
    | [ `String "open_proc"; a; b; l ] ->
      Ode_loggers.open_procedure logger (to_string a) (to_string b) (List.map to_string (to_list l))
    | [ `String "return"; s ] -> Ode_loggers.return logger (to_string s)
    | [ `String "close_proc" ] -> Ode_loggers.close_procedure logger
    | [ `String "print_expr"; init_mode; e ] ->
      let init_mode = opt to_bool init_mode in
      Ode_loggers.print_alg_expr_few_parenthesis ?init_mode (string_of_var_id ?init_mode) logger logger_err
        (expr_of_json e) handler
    | [ `String "is_time"; e ] -> add (string_of_bool (Ode_loggers.is_time (expr_of_json e)))
    | [ `String "smash"; b ] ->
      add (string_of_bool (Ode_loggers.smash_reactions (encoding_of_string (to_string b)) (Obj.magic ())))
    (* Ode_loggers_sig *)
    | [ `String "set_expr"; v; e ] -> Ode_loggers_sig.set_expr logger (var_of_json v) (expr_of_json e)
    | [ `String "get_expr"; v ] ->
      add
        (match Ode_loggers_sig.get_expr logger (var_of_json v) with
        | None -> "None"
        | Some e ->
          Format.asprintf "Some %a"
            (Alg_expr.print (fun f i -> Format.fprintf f "s%i" i) (fun f i -> Format.fprintf f "t%i" i)
               (fun f i -> Format.fprintf f "v%i" i))
            (fst e))
    | [ `String "is_const"; v ] -> add (string_of_bool (Ode_loggers_sig.is_const logger (var_of_json v)))
    | [ `String "fresh_obs" ] -> add (string_of_int (Ode_loggers_sig.get_fresh_obs_id logger))
    | [ `String "fresh_reaction" ] -> add (string_of_int (Ode_loggers_sig.get_fresh_reaction_id logger))
    | [ `String "fresh_meta" ] -> add (string_of_int (Ode_loggers_sig.get_fresh_meta_id logger))
    | [ `String "set_id"; v; s ] -> Ode_loggers_sig.set_id_of_global_parameter logger (var_of_json v) (to_string s)
    | [ `String "get_id"; v ] -> add (Ode_loggers_sig.get_id_of_global_parameter logger (var_of_json v))
    | [ `String "is_dangerous"; v ] -> add (string_of_bool (Ode_loggers_sig.is_dangerous_ode_variable logger (var_of_json v)))
    | [ `String "flag_dangerous"; v; s ] -> Ode_loggers_sig.flag_dangerous logger (var_of_json v) (to_string s)
    | [ `String "alloc_fresh"; a; b ] -> add (Ode_loggers_sig.allocate_fresh_name logger (to_string a) (to_string b))
    | [ `String "allocate"; a ] -> Ode_loggers_sig.allocate logger (to_string a)
    | [ `String "has_forbidden"; s ] -> add (string_of_bool (Ode_loggers_sig.has_forbidden_char logger (to_string s)))
    | [ `String "string_of_variable"; side; v ] ->
      let side = if to_string side = "LHS" then Ode_loggers_sig.LHS else Ode_loggers_sig.RHS in
      add (Ode_loggers_sig.string_of_variable ~side logger (var_of_json v))
    | [ `String "derived"; v; i ] -> add (string_of_var (Ode_loggers_sig.variable_of_derived_variable (var_of_json v) (to_int i)))
    | [ `String "sig_ops"] ->
      add (Ode_loggers_sig.string_of_un_op logger Operator.LOG);
      add (Ode_loggers_sig.string_of_bin_op logger Operator.POW);
      add (Ode_loggers_sig.string_of_compare_op logger Operator.DIFF);
      add (Ode_loggers_sig.string_of_un_bool_op logger Operator.NOT);
      add (Ode_loggers_sig.string_of_bin_bool_op logger Operator.AND)
    | [ `String "print_newline_sig" ] -> Ode_loggers_sig.print_newline logger
    | [ `String "breakable_hint" ] -> Ode_loggers_sig.print_breakable_hint logger
    | [ `String "text"; s ] -> Ode_loggers_sig.fprintf logger "%s" (to_string s)
    (* Lin_comb *)
    | [ `String "lin"; e; sep; product ] ->
      (match Lin.of_expr (fun i -> Ode_loggers_sig.get_expr logger (Ode_loggers_sig.Expr i)) (expr_of_json e) with
      | None -> add "None"
      | Some t ->
        add "Some";
        Lin.print ~sep:(to_string sep) ~product:(to_string product)
          (fun l i -> Ode_loggers_sig.fprintf l "s%i" i)
          (fun l i -> Ode_loggers_sig.fprintf l "t%i" i)
          logger t)
    (* Sbml_backend *)
    | [ `String "sbml_print_comment"; s ] -> Sbml_backend.print_comment logger logger_err (to_string s)
    | [ `String "sbml_string_in_comment"; s ] -> add (Sbml_backend.string_in_comment (to_string s))
    | [ `String "sbml_string_of_variable"; v ] -> add (Sbml_backend.string_of_variable logger svi_l (var_of_json v))
    | [ `String "sbml_unit_of_variable"; v ] ->
      add (match Sbml_backend.unit_of_variable (var_of_json v) with None -> "None" | Some s -> s)
    | [ `String "sbml_print_parameters"; v; n ] ->
      Sbml_backend.print_parameters svi_l logger logger_buffer logger_err (var_of_json v)
        (Nbr.of_yojson n)
    | [ `String "sbml_print_expr"; e ] ->
      Sbml_backend.print_alg_expr_in_sbml svi logger logger_err (expr_of_json e) handler
    | [ `String "sbml_eval_init"; e ] -> add (pr_nbr (Sbml_backend.eval_init_alg_expr logger handler (expr_of_json e)))
    | [ `String "sbml_eval_const"; e ] ->
      add
        (match Sbml_backend.eval_const_alg_expr logger handler (expr_of_json e) with
        | None -> "None"
        | Some n -> "Some " ^ pr_nbr n)
    | [ `String "sbml_substance"; e ] ->
      add (String.concat "," (Mods.StringSet.elements (Sbml_backend.substance_expr_in_sbml logger (expr_of_json e) handler)))
    | [ `String "sbml_time_dep"; e ] ->
      add (string_of_bool (Sbml_backend.maybe_time_dependent_alg_expr_in_sbml logger (expr_of_json e) handler))
    | [ `String "sbml_initial_species"; units; k; name; species ] ->
      Sbml_backend.dump_initial_species ?units:(opt to_string units) logger logger_err handler (to_int k)
        (to_string name) (to_string species)
    | [ `String "sbml_species_ref"; sep; sp; i ] ->
      Sbml_backend.dump_species_reference ?dotnet_sep:(opt to_string sep) logger logger_err (to_int sp) (to_int i)
    | [ `String "sbml_species_ref_list"; sep; l ] ->
      let l = List.map (fun p -> match to_list p with [ a; b ] -> to_int a, to_int b | _ -> failwith "pair") (to_list l) in
      Sbml_backend.dump_list_of_species_reference logger logger_err ?dotnet_sep:(opt to_string sep) l
    | [ `String "sbml_pair"; t; i ] -> Sbml_backend.dump_pair logger logger_err (to_int t, to_int i)
    | [ `String "sbml_kinetic_law"; pc; reactants; vr; correct; nocc ] ->
      let reactants =
        List.map (fun p -> match to_list p with [ a; b ] -> to_int a, to_int b | _ -> failwith "pair") (to_list reactants)
      in
      Sbml_backend.dump_kinetic_law ~propagate_constants:(to_bool pc) svi logger logger_err handler reactants
        (var_of_json vr) (to_int correct) (to_int nocc)
    | [ `String "sbml_token_vector"; rule_id; l ] ->
      Sbml_backend.dump_token_vector (fun x -> x) logger logger_err handler (to_int rule_id)
        (List.map (fun x -> to_int x, ()) (to_list l))
    | [ `String "sbml_time_advance" ] -> Sbml_backend.time_advance logger logger_err
    | [ `String "sbml_open_box"; l; o ] ->
      Sbml_backend.open_box ~options:(fun () -> to_string o) logger logger_err (to_string l)
    | [ `String "sbml_close_box"; l ] -> Sbml_backend.close_box logger logger_err (to_string l)
    | [ `String "sbml_single_box"; l; o ] ->
      Sbml_backend.single_box ~options:(fun () -> to_string o) logger logger_err (to_string l)
    | [ `String "sbml_add_box"; br; l; ld; o; od; inner ] ->
      Sbml_backend.add_box ~break:(to_bool br) ~options:(fun () -> to_string o)
        ~options_dotnet:(fun () -> to_string od) logger logger_err (to_string l) (to_string ld)
        (fun logger _ -> Ode_loggers_sig.fprintf logger "%s" (to_string inner))
    | [ `String (("sbml_products_tokens" | "sbml_reactants_tokens") as w); rule_id; l ] ->
      (if w = "sbml_products_tokens" then Sbml_backend.dump_products_of_token_vector
       else Sbml_backend.dump_reactants_of_token_vector)
        logger logger_err handler (to_int rule_id) (List.map (fun x -> to_int x, ()) (to_list l))
    | [ `String (("sbml_has_products_tokens" | "sbml_has_reactants_tokens") as w); rule_id; l ] ->
      add
        (string_of_bool
           ((if w = "sbml_has_products_tokens" then Sbml_backend.has_products_in_token_vector
             else Sbml_backend.has_reactants_in_token_vector)
              logger handler (to_int rule_id) (List.map (fun x -> to_int x, ()) (to_list l))))
    | _ -> failwith ("oracle: unknown op " ^ Yojson.Basic.to_string op)
  in
  let r, std =
    capture (fun () ->
        List.iteri
          (fun i op ->
            try run_op op with
            | Failure m when String.length m > 7 && String.sub m 0 7 = "oracle:" -> raise (Failure m)
            | e -> add (Printf.sprintf "EXN %i: %s" i (Printexc.to_string e)))
          (to_list (member "ops" req)))
  in
  let exn = match r with Ok () -> `Null | Error e -> `String (Printexc.to_string e) in
  let () = (try Ode_loggers_sig.flush_logger logger with _ -> ()) in
  let () = close_out out_channel in
  let ic = open_in_bin tmp in
  let main = really_input_string ic (in_channel_length ic) in
  close_in ic;
  Sys.remove tmp;
  let buffer =
    match backend with
    | Loggers.SBML ->
      let b = Buffer.create 100 in
      let f = Format.formatter_of_buffer b in
      Ode_loggers_sig.flush_buffer logger_buffer f;
      Format.pp_print_flush f ();
      Buffer.contents b
    | _ -> ""
  in
  let err =
    match backend with
    | Loggers.SBML | Loggers.DOTNET ->
      let b = Buffer.create 100 in
      let f = Format.formatter_of_buffer b in
      Loggers.flush_buffer logger_err f;
      Format.pp_print_flush f ();
      Buffer.contents b
    | _ -> ""
  in
  `Assoc
    [
      "main", `String main;
      "buffer", `String buffer;
      "err", `String err;
      "std", `String std;
      "log", `List (List.rev !log);
      "exn", exn;
    ]

let () =
  try
    while true do
      let line = input_line stdin in
      let answer =
        try run_request (Yojson.Basic.from_string line)
        with e -> `Assoc [ "driver_error", `String (Printexc.to_string e) ]
      in
      print_string (Yojson.Basic.to_string answer);
      print_newline ()
    done
  with End_of_file -> ()
