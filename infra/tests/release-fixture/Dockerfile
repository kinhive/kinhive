FROM python:3-alpine
ARG RELEASE=dev
RUN echo "$RELEASE" > /release
COPY app.py /app.py
ENTRYPOINT ["python3", "/app.py"]
