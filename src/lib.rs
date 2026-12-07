use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint,
    entrypoint::ProgramResult,
    msg,
    program::invoke,
    program_error::ProgramError,
    program_pack::Pack,
    pubkey::Pubkey,
};
use spl_token::{
    instruction::transfer_checked,
    state::{Account as TokenAccount, Mint},
};

/// Default transfer amount in base units when `instruction_data` is empty.
pub const DEFAULT_TRANSFER_AMOUNT: u64 = 100_000_000;

entrypoint!(process_instruction);

/// Parses the transfer amount from `instruction_data`.
///
/// - If `instruction_data` is empty, returns `DEFAULT_TRANSFER_AMOUNT`.
/// - Otherwise, reads the first 8 bytes as a little-endian `u64`.
fn parse_transfer_amount(instruction_data: &[u8]) -> Result<u64, ProgramError> {
    if instruction_data.is_empty() {
        return Ok(DEFAULT_TRANSFER_AMOUNT);
    }
    if instruction_data.len() < 8 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let amount_bytes: [u8; 8] = instruction_data[..8]
        .try_into()
        .map_err(|_| ProgramError::InvalidInstructionData)?;
    Ok(u64::from_le_bytes(amount_bytes))
}

/// Processes an SPL token transfer via Cross-Program Invocation (CPI).
///
/// Expected accounts in order:
/// 0. `[writable]` Source token account
/// 1. `[]` Mint account
/// 2. `[writable]` Destination token account
/// 3. `[signer]` Authority signer (owner or delegate of the source account)
/// 4. `[]` SPL Token program
pub fn process_instruction(
    _program_id: &Pubkey,
    accounts: &[AccountInfo],
    instruction_data: &[u8],
) -> ProgramResult {
    let account_info_iter = &mut accounts.iter();
    let source_account_info = next_account_info(account_info_iter)?;
    let mint_info = next_account_info(account_info_iter)?;
    let destination_account_info = next_account_info(account_info_iter)?;
    let authority_info = next_account_info(account_info_iter)?;
    let token_program_info = next_account_info(account_info_iter)?;

    if !authority_info.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }

    let source_account = TokenAccount::unpack(&source_account_info.try_borrow_data()?)?;
    let mint = Mint::unpack(&mint_info.try_borrow_data()?)?;

    let amount = parse_transfer_amount(instruction_data)?;

    if source_account.amount < amount {
        msg!(
            "Insufficient funds: available {}, requested {}",
            source_account.amount,
            amount
        );
        return Err(ProgramError::InsufficientFunds);
    }

    let transfer_ix = transfer_checked(
        token_program_info.key,
        source_account_info.key,
        mint_info.key,
        destination_account_info.key,
        authority_info.key,
        &[],
        amount,
        mint.decimals,
    )?;

    msg!("Transferring {} base units (decimals: {})", amount, mint.decimals);

    invoke(
        &transfer_ix,
        &[
            source_account_info.clone(),
            mint_info.clone(),
            destination_account_info.clone(),
            authority_info.clone(),
            token_program_info.clone(),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use solana_program_test::{processor, ProgramTest};
    use solana_sdk::{
        instruction::{AccountMeta, Instruction},
        program_pack::Pack,
        signature::{Keypair, Signer},
        system_instruction,
        transaction::Transaction,
    };
    use spl_token::state::Account as SplAccount;

    #[tokio::test]
    async fn test_dynamic_spl_token_transfer() {
        let program_id = Pubkey::new_unique();
        let program_test = ProgramTest::new(
            "token_transfer",
            program_id,
            processor!(process_instruction),
        );

        let (mut banks_client, payer, recent_blockhash) = program_test.start().await;

        let rent = banks_client.get_rent().await.unwrap();
        let mint_rent = rent.minimum_balance(Mint::LEN);
        let account_rent = rent.minimum_balance(SplAccount::LEN);

        let mint_keypair = Keypair::new();
        let mint_authority = Keypair::new();
        let source_owner = Keypair::new();
        let source_account = Keypair::new();
        let destination_account = Keypair::new();

        let decimals: u8 = 6;
        let initial_supply: u64 = 1_000_000_000;
        let transfer_amount: u64 = 250_000_000;

        // Create and initialize Mint, Source Token Account, Destination Token Account, and mint tokens
        let setup_tx = Transaction::new_signed_with_payer(
            &[
                system_instruction::create_account(
                    &payer.pubkey(),
                    &mint_keypair.pubkey(),
                    mint_rent,
                    Mint::LEN as u64,
                    &spl_token::id(),
                ),
                spl_token::instruction::initialize_mint(
                    &spl_token::id(),
                    &mint_keypair.pubkey(),
                    &mint_authority.pubkey(),
                    None,
                    decimals,
                )
                .unwrap(),
                system_instruction::create_account(
                    &payer.pubkey(),
                    &source_account.pubkey(),
                    account_rent,
                    SplAccount::LEN as u64,
                    &spl_token::id(),
                ),
                spl_token::instruction::initialize_account(
                    &spl_token::id(),
                    &source_account.pubkey(),
                    &mint_keypair.pubkey(),
                    &source_owner.pubkey(),
                )
                .unwrap(),
                system_instruction::create_account(
                    &payer.pubkey(),
                    &destination_account.pubkey(),
                    account_rent,
                    SplAccount::LEN as u64,
                    &spl_token::id(),
                ),
                spl_token::instruction::initialize_account(
                    &spl_token::id(),
                    &destination_account.pubkey(),
                    &mint_keypair.pubkey(),
                    &payer.pubkey(),
                )
                .unwrap(),
                spl_token::instruction::mint_to(
                    &spl_token::id(),
                    &mint_keypair.pubkey(),
                    &source_account.pubkey(),
                    &mint_authority.pubkey(),
                    &[],
                    initial_supply,
                )
                .unwrap(),
            ],
            Some(&payer.pubkey()),
            &[
                &payer,
                &mint_keypair,
                &source_account,
                &destination_account,
                &mint_authority,
            ][..],
            recent_blockhash,
        );
        banks_client.process_transaction(setup_tx).await.unwrap();

        // Invoke our program with custom u64 transfer amount (250_000_000)
        let transfer_ix = Instruction::new_with_bytes(
            program_id,
            &transfer_amount.to_le_bytes(),
            vec![
                AccountMeta::new(source_account.pubkey(), false),
                AccountMeta::new_readonly(mint_keypair.pubkey(), false),
                AccountMeta::new(destination_account.pubkey(), false),
                AccountMeta::new_readonly(source_owner.pubkey(), true),
                AccountMeta::new_readonly(spl_token::id(), false),
            ],
        );

        let transfer_tx = Transaction::new_signed_with_payer(
            &[transfer_ix],
            Some(&payer.pubkey()),
            &[&payer, &source_owner],
            recent_blockhash,
        );
        banks_client.process_transaction(transfer_tx).await.unwrap();

        // Verify balances: destination = 250_000_000, source = 750_000_000
        let source_data = banks_client
            .get_account(source_account.pubkey())
            .await
            .unwrap()
            .unwrap();
        let source_state = SplAccount::unpack(&source_data.data).unwrap();
        assert_eq!(source_state.amount, 750_000_000);

        let dest_data = banks_client
            .get_account(destination_account.pubkey())
            .await
            .unwrap()
            .unwrap();
        let dest_state = SplAccount::unpack(&dest_data.data).unwrap();
        assert_eq!(dest_state.amount, 250_000_000);
    }
}
