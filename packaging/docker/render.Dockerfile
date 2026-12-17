# Image for pagefern-render (the template server). The release workflow
# builds it from the static Linux binaries it has just made:
#   context/bin/amd64/pagefern-render, context/bin/arm64/pagefern-render
#   context/templates/  the sample templates, loaded by default
# Mount your own folder over /templates to serve your templates.
FROM scratch
ARG TARGETARCH
COPY bin/${TARGETARCH}/pagefern-render /usr/local/bin/pagefern-render
COPY templates /templates
USER 65534:65534
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/pagefern-render"]
CMD ["serve", "--templates", "/templates", "--listen", "0.0.0.0:8080"]
