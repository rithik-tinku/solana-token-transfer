# Native Rust Solana SPL Token Transfer

A native Rust Solana program that transfers SPL tokens via Cross-Program Invocation (CPI) using `spl_token::instruction::transfer_checked`.

## Accounts

`process_instruction` expects the following accounts in order:

1. `source_token_account` (writable) — Source SPL token account.
2. `mint_account` (read-only) — SPL Token Mint account (unpacked to read `mint.decimals`).
3. `destination_token_account` (writable) — Destination SPL token account.
4. `authority_signer` (signer) — Owner or delegate authorized to transfer from the source account.
5. `token_program` (read-only) — SPL Token program (`spl_token::id()`).

## Dynamic `u64` Transfer Amount

- **Custom amount:** Pass an 8-byte little-endian `u64` in `instruction_data` (`u64::to_le_bytes`). The program reads the first 8 bytes via `u64::from_le_bytes`.
- **Fixed-amount fallback:** If `instruction_data` is empty, the program falls back to `DEFAULT_TRANSFER_AMOUNT` (`100_000_000` base units).
- **Balance check:** Before invoking the SPL Token program, `process_instruction` unpacks `source_token_account` and verifies `source_account.amount >= amount`, returning `ProgramError::InsufficientFunds` otherwise.

## Cross-Program Invocation (CPI)

The program constructs a `transfer_checked` instruction with `mint.decimals` and executes it via `solana_program::program::invoke`, passing the 5 required `AccountInfo`s so the SPL Token program validates ownership, mint matching, decimals, and signature.

## Testing

Run the `solana-program-test` integration test:

```bash
cargo test
```
