# Sionna RT engine service (ADR-0006, ADR-0007). One container per simulator.
# CPU by default: Dr.Jit's LLVM backend. On NVIDIA hosts the same image runs on the GPU when the
# container is given a GPU (CUDA variant is chosen at start-up if available).
FROM python:3.12-slim-bookworm

ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 PIP_NO_CACHE_DIR=1
# libLLVM for the Dr.Jit CPU backend, libatomic for Dr.Jit itself, libgl for Mitsuba.
RUN apt-get update && apt-get install -y --no-install-recommends libllvm15 libgl1 libatomic1 \
    && rm -rf /var/lib/apt/lists/*
ENV DRJIT_LIBLLVM_PATH=/usr/lib/x86_64-linux-gnu/libLLVM-15.so.1

WORKDIR /app
COPY requirements.txt .
RUN pip install -r requirements.txt
COPY service.py .

# Scenes and results are exchanged through a mounted directory.
VOLUME ["/scenes"]
EXPOSE 8601
# Dr.Jit caches compiled kernels under $HOME/.drjit: give the unprivileged user a home.
RUN mkdir -p /home/engine && chown 1000:1000 /home/engine
ENV HOME=/home/engine
USER 1000:1000
CMD ["uvicorn", "service:app", "--host", "0.0.0.0", "--port", "8601", "--workers", "1"]
