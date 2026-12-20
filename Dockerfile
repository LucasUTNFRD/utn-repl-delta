FROM eclipse-temurin:21-jre-noble

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl python3 \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY ci/tlc ci/tlc
COPY spec/ spec/

ENV TLC_REPORT_DIR=/evidence
ENTRYPOINT ["./ci/tlc"]
