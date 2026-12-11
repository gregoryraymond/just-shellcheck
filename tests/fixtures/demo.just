set shell := ["bash", "-uc"]

export GREETING := "hello"
version := `git describe --tags | sed s/v//`

# Build the frontend
build target="release":
    cd frontend
    npm run build -- --mode {{target}}
    echo "built {{target}}"

clean dir:
	rm -rf {{dir}}/*
	FILES=$(ls $dir)

greet name:
    @echo "$GREETING $1"
    @echo $GREETING

deploy:
    #!/usr/bin/env bash
    for f in $(ls *.txt); do
      cat $f
    done
    [ {{version}} == "1" ] && echo one

[script("bash")]
check:
    if [ -z $UNSET ]; then echo empty; fi

py:
    #!/usr/bin/env python3
    print("not shell")
