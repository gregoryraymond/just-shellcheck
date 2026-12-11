set shell := ["bash", "-uc"]

export GREETING := "hello"
version := `git describe --tags | sed s/v//`

# Build the frontend
build target="release":
    cd frontend && npm run build -- --mode {{quote(target)}}
    @echo "built {{target}}"

clean $dir:
	rm -rf {{quote(dir)}}/*
	FILES=$(ls "$dir")

[positional-arguments]
greet name:
    @echo "$GREETING $1"
    @echo "$GREETING"

deploy:
    #!/usr/bin/env bash
    set -euo pipefail
    for f in $(ls *.txt); do
      cat "$f"
    done
    [ {{quote(version)}} == "1" ] && echo one

[script("bash")]
check:
    set -euo pipefail
    if [ -z "$UNSET" ]; then echo empty; fi

py:
    #!/usr/bin/env python3
    print("not shell")
