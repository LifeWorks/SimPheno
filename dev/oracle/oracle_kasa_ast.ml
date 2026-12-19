(* Phase 8d test support (fork J): the AST of a model as KaSaAgent's INIT
   request carries it.
   Usage: oracle_kasa_ast.exe 3|4 FILE... ; prints
   Yojson.Basic.to_string (Ast.compil_to_json compil) on stdout. *)

let () =
  let syntax = if Sys.argv.(1) = "3" then Ast.V3 else Ast.V4 in
  let files = List.tl (List.tl (Array.to_list Sys.argv)) in
  let compil = Cli_init.get_ast_from_list_of_files syntax files in
  let () = Format.pp_print_flush Format.std_formatter () in
  print_string (Yojson.Basic.to_string (Ast.compil_to_json compil))
