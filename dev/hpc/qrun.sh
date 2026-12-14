#!/bin/bash
# Run a command as a PBS batch job instead of on the login node.
#
#   dev/hpc/qrun.sh [-n NCPUS] [-t WALLTIME] [-m MEM] [-N NAME] [-q QUEUE] [-H HOST] [-b] -- CMD [ARGS...]
#
# -n  cores (default 8; one node has 48-64)   -t  walltime (default 04:00:00)
# -m  memory (default 32gb)                    -N  job name (default kappa)
# -q  queue (default batch)                   -H  run on this node (e.g. to avoid a
#                                                  broken one, or to benchmark on one host)
# -b  block: wait for the job to finish and exit with the command's status
#     (qsub -W block=true); without -b, print the job id and return.
#
# The job runs in the current directory with the kappa-oracle opam switch
# and ~/.cargo/bin on PATH, JOBS set to NCPUS, and TMPDIR on the node's
# local disk. stdout+stderr go to $QRUN_LOGDIR/NAME.JOBID.log (default
# /data/fengs/kappa-hpc/logs). Paths given to CMD must be on shared storage
# (/data or /home), not the login node's /tmp.
set -eu
NCPUS=8; WALL=04:00:00; MEM=32gb; NAME=kappa; QUEUE=batch; HOST=; BLOCK=
while [ $# -gt 0 ]; do
  case $1 in
    -n) NCPUS=$2; shift 2 ;;
    -t) WALL=$2; shift 2 ;;
    -m) MEM=$2; shift 2 ;;
    -N) NAME=$2; shift 2 ;;
    -q) QUEUE=$2; shift 2 ;;
    -H) HOST=$2; shift 2 ;;
    -b) BLOCK=1; shift ;;
    --) shift; break ;;
    *) echo "qrun.sh: unknown option $1" >&2; exit 2 ;;
  esac
done
[ $# -gt 0 ] || { echo "usage: $0 [-n N] [-t HH:MM:SS] [-m MEM] [-N NAME] [-b] -- CMD..." >&2; exit 2; }
LOGDIR=${QRUN_LOGDIR:-/data/fengs/kappa-hpc/logs}
mkdir -p "$LOGDIR"
SCRIPT=$(mktemp "$LOGDIR/.job-XXXXXX.sh")
{
  echo "#!/bin/bash"
  echo "#PBS -N $NAME"
  echo "#PBS -q $QUEUE"
  echo "#PBS -l select=1:ncpus=$NCPUS:mem=$MEM${HOST:+:host=$HOST}"
  echo "#PBS -l walltime=$WALL"
  echo "#PBS -j oe"
  echo "#PBS -o $LOGDIR/$NAME.pbs.out"
  echo 'export PATH="$HOME/.cargo/bin:$HOME/.linuxbrew/bin:$PATH"'
  echo 'eval "$(opam env --switch=kappa-oracle)"'
  echo "export JOBS=$NCPUS CARGO_BUILD_JOBS=$NCPUS"
  echo 'export TMPDIR=$(mktemp -d "/tmp/kappa-$PBS_JOBID-XXXXXX"); trap '"'"'rm -rf "$TMPDIR"'"'"' EXIT'
  echo 'ulimit -s 8192   # compute nodes default to an unlimited stack; OCaml then recurses for GBs instead of raising Stack_overflow'
  printf 'cd %q\n' "$PWD"
  printf 'exec > %q.${PBS_JOBID%%%%.*}.log 2>&1\n' "$LOGDIR/$NAME"
  echo 'echo "== $(hostname) $(date) job $PBS_JOBID"'
  printf '%q ' "$@"; echo
  echo 'st=$?; echo "== exit $st $(date)"; exit $st'
} > "$SCRIPT"
if [ -n "$BLOCK" ]; then
  set +e
  JID=$(qsub -W block=true "$SCRIPT"); st=$?
  echo "job $JID finished (exit $st); log: $LOGDIR/$NAME.${JID%%.*}.log" >&2
  exit $st
else
  JID=$(qsub "$SCRIPT")
  echo "$JID  log: $LOGDIR/$NAME.${JID%%.*}.log"
fi
