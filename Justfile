tlc:
    ./ci/tlc

tlc-docker:
    docker build --tag repldelta-tlc .
    mkdir -p target/tlc
    docker run --rm --user "$(id -u):$(id -g)" --mount "type=bind,source=$PWD/target/tlc,target=/evidence" repldelta-tlc
