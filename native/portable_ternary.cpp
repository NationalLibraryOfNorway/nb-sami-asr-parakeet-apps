#include "ternary_kernels.hpp"

// Tell parakeet.cpp to use its portable scalar path for ternary models.
// Neither bundled model is ternary, so their optimized GGML paths are unchanged.
namespace pk {
const TernaryKernel* ternary_kernel_neon() { return nullptr; }
const TernaryKernel* ternary_kernel_x86_vnni() { return nullptr; }
const TernaryKernel* ternary_kernel_x86_avx2() { return nullptr; }
const TernaryQuant* ternary_quant_x86_avx512() { return nullptr; }
const TernaryQuant* ternary_quant_x86_avx2() { return nullptr; }
}
