use std::{error::Error, path::PathBuf};

use chrono::NaiveDate;
use clap::Parser;
use regex::Regex;
use serde::{Deserialize, Deserializer, Serialize, de};

lazy_static::lazy_static! {
    static ref CURRENCY_REGEX: Regex = Regex::new(r"[^\d\.-]").unwrap();
}

const ZERO_TAX_RATE: &str = "No VAT";
const REDUCED_TAX_RATE: &str = "5% (VAT on Expenses)";
const STANDARD_TAX_RATE: &str = "20% (VAT on Expenses)";

#[derive(Debug, Parser)]
struct Cli {
    input: PathBuf,

    #[arg(short, long)]
    cutoff: Option<NaiveDate>,
}

#[derive(Debug, Default, Serialize)]
struct XeroInvoiceLine {
    #[serde(rename = "*ContactName")]
    contact_name: String,
    #[serde(rename = "EmailAddress")]
    email_address: Option<String>,
    #[serde(rename = "POAddressLine1")]
    po_address_line_1: Option<String>,
    #[serde(rename = "POAddressLine2")]
    po_address_line_2: Option<String>,
    #[serde(rename = "POAddressLine3")]
    po_address_line_3: Option<String>,
    #[serde(rename = "POAddressLine4")]
    po_address_line_4: Option<String>,
    #[serde(rename = "POCity")]
    po_city: Option<String>,
    #[serde(rename = "PORegion")]
    po_region: Option<String>,
    #[serde(rename = "POPostalCode")]
    po_postal_code: Option<String>,
    #[serde(rename = "POCountry")]
    po_country: Option<String>,
    #[serde(rename = "*InvoiceNumber")]
    invoice_number: String,
    #[serde(rename = "*InvoiceDate")]
    invoice_date: String,
    #[serde(rename = "*DueDate")]
    due_date: String,
    #[serde(rename = "Total")]
    total: String,
    #[serde(rename = "InventoryItemCode")]
    inventory_item_code: Option<String>,
    #[serde(rename = "Description")]
    description: Option<String>,
    #[serde(rename = "*Quantity")]
    quantity: usize,
    #[serde(rename = "*UnitAmount")]
    unit_amount: String,
    #[serde(rename = "*AccountCode")]
    account_code: String,
    #[serde(rename = "*TaxType")]
    tax_type: String,
    #[serde(rename = "TaxAmount")]
    tax_amount: String,
    #[serde(rename = "TrackingName1")]
    tracking_name_1: Option<String>,
    #[serde(rename = "TrackingOption1")]
    tracking_option_1: Option<String>,
    #[serde(rename = "TrackingName2")]
    tracking_name_2: Option<String>,
    #[serde(rename = "TrackingOption2")]
    tracking_option_2: Option<String>,
    #[serde(rename = "Currency")]
    currency: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
struct BookerInvoice {
    #[serde(rename = "Date", deserialize_with = "deserialize_date")]
    date: NaiveDate,
    #[serde(rename = "Time")]
    time: String,
    #[serde(rename = "Invoice No")]
    invoice_no: String,
    #[serde(rename = "Total Items")]
    total_items: String,
    #[serde(rename = "5% Goods Ex Vat")]
    reduced_goods_ex_vat: String,
    #[serde(rename = "5% Vat")]
    reduced_vat: String,
    #[serde(rename = "20% Goods Ex Vat")]
    standard_goods_ex_vat: String,
    #[serde(rename = "20% Vat")]
    standard_vat: String,
    #[serde(rename = "0% Goods")]
    zero_goods: String,
    #[serde(rename = "Total Goods")]
    total_goods: String,
    #[serde(rename = "Total Vat")]
    total_vat: String,
    #[serde(rename = "Invoice Total")]
    invoice_total: String,
}

enum InvoiceTaxLine<'a> {
    Zero(&'a BookerInvoice),
    Reduced(&'a BookerInvoice),
    Standard(&'a BookerInvoice),
}

impl From<InvoiceTaxLine<'_>> for XeroInvoiceLine {
    fn from(line: InvoiceTaxLine<'_>) -> Self {
        let mut res = XeroInvoiceLine::default();

        match line {
            InvoiceTaxLine::Zero(inv)
            | InvoiceTaxLine::Reduced(inv)
            | InvoiceTaxLine::Standard(inv) => {
                res.contact_name = "Booker".to_string();
                res.account_code = "310".to_string(); // Cost of Goods Sold
                res.currency = Some("GBP".to_string());
                res.invoice_date = inv.date.format("%d/%m/%Y").to_string();
                res.due_date = inv.date.format("%d/%m/%Y").to_string();
                res.invoice_number = inv.invoice_no[3..].to_string();
                res.quantity = 1;
                res.total = clean_money(&inv.invoice_total);
            }
        }

        match line {
            InvoiceTaxLine::Zero(inv) => {
                res.description = Some("Zero-Rated Stock".to_string());
                res.unit_amount = clean_money(&inv.zero_goods);
                res.tax_type = ZERO_TAX_RATE.to_owned();
                res.tax_amount = "0.00".to_string();
            }
            InvoiceTaxLine::Reduced(inv) => {
                res.description = Some("Reduced-Rate Stock".to_string());
                res.unit_amount = clean_money(&inv.reduced_goods_ex_vat);
                res.tax_type = REDUCED_TAX_RATE.to_owned();
                res.tax_amount = clean_money(&inv.reduced_vat);
            }
            InvoiceTaxLine::Standard(inv) => {
                res.description = Some("Standard-Rate Stock".to_string());
                res.unit_amount = clean_money(&inv.standard_goods_ex_vat);
                res.tax_type = STANDARD_TAX_RATE.to_owned();
                res.tax_amount = clean_money(&inv.standard_vat);
            }
        }

        res
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let cli = Cli::parse();

    // Decode non-UTF8 CSV (likely Windows-1252) to UTF-8 first.
    let bytes = std::fs::read(&cli.input)?;
    let (decoded, _, _) = encoding_rs::WINDOWS_1252.decode(&bytes);

    let mut writer = csv::Writer::from_writer(std::io::stdout());
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(decoded.as_bytes());

    for row in reader.deserialize() {
        let inv: BookerInvoice = row?;

        if let Some(cutoff) = cli.cutoff {
            if inv.date < cutoff {
                continue;
            }
        }

        writer.serialize::<XeroInvoiceLine>(InvoiceTaxLine::Zero(&inv).into())?;
        writer.serialize::<XeroInvoiceLine>(InvoiceTaxLine::Reduced(&inv).into())?;
        writer.serialize::<XeroInvoiceLine>(InvoiceTaxLine::Standard(&inv).into())?;
    }

    writer.flush()?;

    Ok(())
}

fn clean_money(s: &str) -> String {
    CURRENCY_REGEX.replace_all(s, "").into_owned()
}

fn deserialize_date<'de, D>(deserializer: D) -> Result<NaiveDate, D::Error>
where
    D: Deserializer<'de>,
{
    let s = String::deserialize(deserializer)?;
    NaiveDate::parse_from_str(&s, "%d/%m/%Y").map_err(de::Error::custom)
}
