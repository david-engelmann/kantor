from collections.abc import Sequence
from typing import Literal, final

__all__ = [
    "CompiledPacket",
    "ContextAtom",
    "ContextCompiler",
    "DropReason",
    "TrustTier",
    "WriteDecision",
]

@final
class TrustTier:
    Trusted: TrustTier
    Internal: TrustTier
    ExternalUntrusted: TrustTier
    def __int__(self) -> int: ...
    def __eq__(self, value: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    def __repr__(self) -> str: ...

@final
class DropReason:
    BelowShadowPrice: DropReason
    ContextRot: DropReason
    BudgetExceeded: DropReason
    def __int__(self) -> int: ...
    def __eq__(self, value: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    def __repr__(self) -> str: ...

_TrustTierInput = (
    TrustTier
    | Literal[
        "trusted",
        "internal",
        "external_untrusted",
        "Trusted",
        "Internal",
        "ExternalUntrusted",
    ]
)

@final
class ContextAtom:
    def __new__(
        cls,
        id: str,
        tokens: int,
        expected_gain: float,
        hop_depth: int = 0,
        branching_factor: float = 1.0,
        cache_prefix_group: str | None = None,
        is_cached_prefix: bool = False,
        trust_tier: _TrustTierInput | None = None,
        dependencies: Sequence[str] | None = None,
    ) -> ContextAtom: ...
    @property
    def id(self) -> str: ...
    @property
    def tokens(self) -> int: ...
    @property
    def expected_gain(self) -> float: ...
    @property
    def hop_depth(self) -> int: ...
    @property
    def branching_factor(self) -> float: ...
    @property
    def cache_prefix_group(self) -> str | None: ...
    @property
    def is_cached_prefix(self) -> bool: ...
    @property
    def trust_tier(self) -> TrustTier: ...
    @property
    def dependencies(self) -> list[str]: ...
    def __repr__(self) -> str: ...

@final
class CompiledPacket:
    @property
    def selected_ids(self) -> list[str]: ...
    @property
    def dropped(self) -> dict[str, DropReason]: ...
    @property
    def raw_tokens(self) -> int: ...
    @property
    def effective_tokens(self) -> float: ...
    @property
    def cache_savings_tokens(self) -> float: ...
    @property
    def total_utility(self) -> float: ...
    @property
    def implied_lambda(self) -> float: ...
    def __repr__(self) -> str: ...

@final
class WriteDecision:
    @property
    def approved(self) -> bool: ...
    @property
    def should_write(self) -> bool: ...
    @property
    def pv_reads(self) -> float: ...
    @property
    def write_cost(self) -> float: ...
    @property
    def net_value(self) -> float: ...
    def __bool__(self) -> bool: ...
    def __repr__(self) -> str: ...

@final
class ContextCompiler:
    def __new__(
        cls,
        shadow_price: float,
        cache_discount: float = 0.1,
        untrusted_surcharge: float = 1.5,
        rot_threshold: int | None = None,
        rot_rate: float = 0.0,
    ) -> ContextCompiler: ...
    @property
    def shadow_price(self) -> float: ...
    @property
    def cache_discount(self) -> float: ...
    @property
    def untrusted_surcharge(self) -> float: ...
    @property
    def rot_threshold(self) -> int | None: ...
    @property
    def rot_rate(self) -> float: ...
    def compile(
        self,
        atoms: Sequence[ContextAtom],
        budget_tokens: int | None = None,
    ) -> CompiledPacket: ...
    def should_write(
        self,
        write_tokens: int,
        expected_reads: float,
        gain_per_read: float,
        decay_rate: float = 0.0,
    ) -> WriteDecision: ...
