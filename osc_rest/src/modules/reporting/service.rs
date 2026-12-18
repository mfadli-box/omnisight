use std::time::Duration;

use aws_sdk_s3::{primitives::ByteStream, Client};
use chrono::{Days, NaiveDate, Utc};
use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str};
use rust_xlsxwriter::{Color, Format, Workbook};
use serde_json::Value;
use tokio::time::{interval, timeout, MissedTickBehavior};
use uuid::Uuid;

use crate::{
    config::DmsRustFsConfig,
    infrastructure::connectors::rustfs,
    modules::reporting::model::{
        ClaimedReport, DailySummaryDTO, GenerateReportRequest, MonthlySummaryDTO, ReportError,
        ReportFormat, ReportJobDTO, ReportPage, ReportPageQuery, ReportScope, ReportTable,
        ReportTemplateDTO, SummaryQuery,
    },
    modules::reporting::repository::ReportingRepository,
};

const BUCKET: &str = "reports";
const STORAGE_TIMEOUT: Duration = Duration::from_secs(30);

pub struct ReportingService {
    repository: ReportingRepository,
    storage: Option<Client>,
}

pub(crate) struct ReportDownload {
    pub stream: ByteStream,
    pub size: i64,
    pub format: ReportFormat,
}

impl ReportingService {
    pub fn archive_client(&self) -> Option<Client> {
        self.storage.clone()
    }

    pub fn new(repository: ReportingRepository, config: Option<DmsRustFsConfig>) -> Self {
        Self {
            repository,
            storage: config.map(|config| rustfs::client(config, "omnisight-reporting")),
        }
    }

    pub(crate) async fn enqueue(
        &self,
        scope: ReportScope,
        request: GenerateReportRequest,
    ) -> Result<ReportJobDTO, ReportError> {
        validate_dates(request.from, request.to)?;
        self.storage.as_ref().ok_or(ReportError::Unavailable)?;
        self.repository.enqueue(scope, request).await
    }

    pub(crate) async fn templates(
        &self,
        scope: ReportScope,
    ) -> Result<Vec<ReportTemplateDTO>, ReportError> {
        self.repository.templates(scope).await
    }

    pub(crate) async fn jobs(
        &self,
        scope: ReportScope,
        query: ReportPageQuery,
    ) -> Result<ReportPage, ReportError> {
        if query.page == 0 || !(1..=100).contains(&query.page_size) {
            return Err(ReportError::Invalid);
        }
        self.repository.jobs(scope, query).await
    }

    pub(crate) async fn job(
        &self,
        scope: ReportScope,
        id: Uuid,
    ) -> Result<ReportJobDTO, ReportError> {
        self.repository.job(scope, id).await
    }

    pub(crate) async fn daily(
        &self,
        scope: ReportScope,
        query: SummaryQuery,
    ) -> Result<Vec<DailySummaryDTO>, ReportError> {
        let (from, to) = summary_dates(query)?;
        self.repository.daily(scope, from, to).await
    }

    pub(crate) async fn monthly(
        &self,
        scope: ReportScope,
        query: SummaryQuery,
    ) -> Result<Vec<MonthlySummaryDTO>, ReportError> {
        let (from, to) = summary_dates(query)?;
        self.repository.monthly(scope, from, to).await
    }

    pub(crate) async fn download(
        &self,
        scope: ReportScope,
        id: Uuid,
    ) -> Result<ReportDownload, ReportError> {
        let (key, size, format) = self.repository.download(scope, id).await?;
        let storage = self.storage.as_ref().ok_or(ReportError::Unavailable)?;
        let get = storage.get_object().bucket(BUCKET).key(key).send();
        match timeout(STORAGE_TIMEOUT, get).await {
            Ok(Ok(object)) if object.content_length() == Some(size) => Ok(ReportDownload {
                stream: object.body,
                size,
                format,
            }),
            _ => Err(ReportError::Unavailable),
        }
    }

    pub async fn run(&self) {
        let Some(storage) = &self.storage else { return };
        let mut ticks = interval(Duration::from_secs(1));
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            ticks.tick().await;
            match self.repository.claim().await {
                Ok(Some(claim)) => self.process(storage, claim).await,
                Ok(None) => {}
                Err(_) => ticks.reset_after(Duration::from_secs(5)),
            }
        }
    }

    async fn process(&self, storage: &Client, claim: ClaimedReport) {
        let key = format!(
            "{}/{}/{}.{}",
            claim.job.company_id,
            claim.job.job_id,
            claim.lease_id,
            claim.format_type.extension()
        );
        let output = self.generate(storage, &claim, &key).await;
        let completion = self
            .repository
            .complete_job(&claim, output.map(|size| (key.as_str(), size)))
            .await;
        // Hanya hapus objek ketika database memastikan lease sudah digantikan.
        if matches!(completion, Ok(false)) && output.is_ok() {
            let _ = timeout(
                STORAGE_TIMEOUT,
                storage.delete_object().bucket(BUCKET).key(&key).send(),
            )
            .await;
        }
        if output.is_err() || completion.is_err() {
            tracing::warn!(job_id = %claim.job.job_id, "RP01 report attempt failed");
        }
    }

    async fn generate(
        &self,
        storage: &Client,
        claim: &ClaimedReport,
        key: &str,
    ) -> Result<i64, &'static str> {
        let tables = match timeout(Duration::from_secs(90), self.repository.data(claim)).await {
            Ok(Ok(tables)) => tables,
            Ok(Err(ReportError::TooManyRows)) => return Err("report_row_limit_exceeded"),
            _ => return Err("report_data_unavailable"),
        };
        let title = claim.name.clone();
        let dates = format!("{} to {} UTC", claim.job.from_date, claim.job.to_date);
        let format = claim.format_type;
        let bytes = tokio::task::spawn_blocking(move || match format {
            ReportFormat::Pdf => Ok(render_pdf(&title, &dates, &tables)),
            ReportFormat::Xlsx => render_xlsx(&title, &dates, &tables),
        })
        .await
        .map_err(|_| "report_render_failed")?
        .map_err(|_| "report_render_failed")?;

        let size = bytes.len() as i64;
        let upload = storage
            .put_object()
            .bucket(BUCKET)
            .key(key)
            .content_type(format.mime())
            .content_length(size)
            .body(ByteStream::from(bytes))
            .send();
        match timeout(STORAGE_TIMEOUT, upload).await {
            Ok(Ok(_)) => Ok(size),
            _ => Err("report_storage_unavailable"),
        }
    }
}

fn summary_dates(query: SummaryQuery) -> Result<(NaiveDate, NaiveDate), ReportError> {
    let today = Utc::now().date_naive();
    let to = query
        .to
        .unwrap_or_else(|| today.pred_opt().expect("today has a predecessor"));
    let from = query
        .from
        .unwrap_or_else(|| to.checked_sub_days(Days::new(29)).unwrap_or(to));
    validate_dates(from, to)?;
    Ok((from, to))
}

fn validate_dates(from: NaiveDate, to: NaiveDate) -> Result<(), ReportError> {
    let earliest = NaiveDate::from_ymd_opt(1, 1, 1).expect("valid first year");
    if from < earliest
        || to > Utc::now().date_naive()
        || !(0..=365).contains(&(to - from).num_days())
    {
        return Err(ReportError::Invalid);
    }
    Ok(())
}

fn value_text(value: &Value) -> String {
    match value {
        Value::Null => "-".to_owned(),
        Value::String(text) => text.clone(),
        value => value.to_string(),
    }
}

fn render_xlsx(
    title: &str,
    dates: &str,
    tables: &[ReportTable],
) -> Result<Vec<u8>, rust_xlsxwriter::XlsxError> {
    let mut workbook = Workbook::new();
    let header = Format::new()
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(0x17365D));
    let summary = workbook.add_worksheet().set_name("Summary")?;
    summary.set_column_width(0, 29)?.set_column_width(1, 45)?;
    summary.write_string_with_format(0, 0, title, &header)?;
    summary
        .write_string(1, 0, "Period")?
        .write_string(1, 1, dates)?;
    if let Some(daily) = tables.iter().find(|table| table.title == "Daily metrics") {
        let last_row = daily.rows.len().max(1) + 1;
        for (row, label, column, source_column) in [
            (3, "Tickets opened", "E", 4),
            (4, "Tickets resolved", "F", 5),
            (5, "Security events", "G", 6),
        ] {
            let total: i64 = daily
                .rows
                .iter()
                .filter_map(|values| values[source_column].as_i64())
                .sum();
            let formula = rust_xlsxwriter::Formula::new(format!(
                "=SUM('Daily metrics'!{column}2:{column}{last_row})"
            ))
            .set_result(total.to_string());
            summary
                .write_string(row, 0, label)?
                .write_formula(row, 1, formula)?;
        }
    }
    for table in tables {
        let sheet = workbook.add_worksheet().set_name(table.title)?;
        sheet.set_freeze_panes(1, 0)?;
        for (column, title) in table.headers.iter().enumerate() {
            sheet.set_column_width(column as u16, (title.len() + 4).max(14) as f64)?;
            sheet.write_string_with_format(0, column as u16, *title, &header)?;
        }
        for (index, row) in table.rows.iter().enumerate() {
            for (column, value) in row.iter().enumerate() {
                let (row, column) = (index as u32 + 1, column as u16);
                if let Some(number) = value.as_f64() {
                    sheet.write_number(row, column, number)?;
                } else if let Some(text) = value.as_str() {
                    sheet.write_string(row, column, text)?;
                }
            }
        }
        if !table.rows.is_empty() {
            sheet.autofilter(
                0,
                0,
                table.rows.len() as u32,
                table.headers.len() as u16 - 1,
            )?;
        }
    }
    workbook.save_to_buffer()
}

fn pdf_text(content: &mut Content, x: f32, y: f32, size: f32, text: &str) {
    let text: Vec<u8> = text
        .chars()
        .map(|ch| {
            if ch.is_ascii_graphic() || ch == ' ' {
                ch as u8
            } else {
                b'?'
            }
        })
        .collect();
    content
        .begin_text()
        .set_font(Name(b"F1"), size)
        .next_line(x, y)
        .show(Str(&text))
        .end_text();
}

fn chart(content: &mut Content, table: &ReportTable) {
    let values = match table.title {
        "Daily metrics" => ["Opened", "Resolved", "Security events"]
            .into_iter()
            .zip([4, 5, 6])
            .map(|(label, index)| {
                (
                    label,
                    table
                        .rows
                        .iter()
                        .filter_map(|row| row[index].as_i64())
                        .sum(),
                )
            })
            .collect::<Vec<_>>(),
        "Server status" => ["ONLINE", "OFFLINE", "MAINTENANCE"]
            .into_iter()
            .map(|status| {
                (
                    status,
                    table.rows.iter().filter(|row| row[1] == status).count() as i64,
                )
            })
            .collect(),
        "Resolved tickets" => ["Met", "Breached"]
            .into_iter()
            .map(|status| {
                (
                    status,
                    table.rows.iter().filter(|row| row[4] == status).count() as i64,
                )
            })
            .collect(),
        _ => vec![("Records", table.rows.len() as i64)],
    };
    let max = values
        .iter()
        .map(|(_, value)| *value)
        .max()
        .unwrap_or(0)
        .max(1);
    for (index, (label, value)) in values.into_iter().enumerate() {
        let y = 477.0 - index as f32 * 15.0;
        pdf_text(content, 35.0, y, 9.0, label);
        content
            .set_fill_rgb(0.12, 0.39, 0.63)
            .rect(135.0, y - 2.0, 380.0 * (value as f32 / max as f32), 9.0)
            .fill_nonzero();
        content.set_fill_rgb(0.08, 0.13, 0.20);
        pdf_text(content, 525.0, y, 9.0, &value.to_string());
    }
}

fn render_pdf(title: &str, dates: &str, tables: &[ReportTable]) -> Vec<u8> {
    let mut pdf = Pdf::new();
    let tree = Ref::new(2);
    let font = Ref::new(3);
    pdf.catalog(Ref::new(1)).pages(tree);
    pdf.type1_font(font).base_font(Name(b"Courier"));
    let mut pages = Vec::new();
    for table in tables {
        let width = 772.0 / table.headers.len() as f32;
        let chars_per_line = ((width - 12.0) / 4.8) as usize;
        let mut cursor = 0;
        loop {
            let page_id = Ref::new(4 + 2 * pages.len() as i32);
            let stream_id = Ref::new(page_id.get() + 1);
            pages.push(page_id);
            let mut page = pdf.page(page_id);
            page.media_box(Rect::new(0.0, 0.0, 842.0, 595.0))
                .parent(tree)
                .contents(stream_id);
            page.resources().fonts().pair(Name(b"F1"), font);
            page.finish();

            let mut content = Content::new();
            content
                .set_fill_rgb(0.09, 0.18, 0.30)
                .rect(0.0, 510.0, 842.0, 85.0)
                .fill_nonzero();
            content.set_fill_rgb(1.0, 1.0, 1.0);
            pdf_text(&mut content, 35.0, 552.0, 19.0, title);
            pdf_text(&mut content, 35.0, 530.0, 10.0, dates);
            content.set_fill_rgb(0.08, 0.13, 0.20);
            if cursor == 0 {
                chart(&mut content, table);
            }
            pdf_text(&mut content, 35.0, 414.0, 13.0, table.title);
            content
                .set_fill_rgb(0.09, 0.18, 0.30)
                .rect(35.0, 380.0, 772.0, 23.0)
                .fill_nonzero();
            content.set_fill_rgb(1.0, 1.0, 1.0);
            for (column, label) in table.headers.iter().enumerate() {
                pdf_text(
                    &mut content,
                    41.0 + width * column as f32,
                    388.0,
                    8.0,
                    label,
                );
            }
            let mut top = 380.0;
            if table.rows.is_empty() {
                content.set_fill_rgb(0.08, 0.13, 0.20);
                pdf_text(
                    &mut content,
                    41.0,
                    364.0,
                    9.0,
                    "No records for this period.",
                );
            }
            while let Some(row) = table.rows.get(cursor) {
                let cells: Vec<Vec<char>> = row
                    .iter()
                    .map(|value| value_text(value).chars().collect())
                    .collect();
                let lines = cells
                    .iter()
                    .map(|cell| cell.len().div_ceil(chars_per_line))
                    .max()
                    .unwrap_or(1);
                let height = 9.0 + lines.max(1) as f32 * 11.0;
                if top - height < 48.0 {
                    break;
                }
                if cursor % 2 == 0 {
                    content
                        .set_fill_rgb(0.92, 0.95, 0.98)
                        .rect(35.0, top - height, 772.0, height)
                        .fill_nonzero();
                }
                content.set_fill_rgb(0.08, 0.13, 0.20);
                for (column, cell) in cells.iter().enumerate() {
                    for (line, chars) in cell.chunks(chars_per_line).enumerate() {
                        pdf_text(
                            &mut content,
                            41.0 + width * column as f32,
                            top - 13.0 - 11.0 * line as f32,
                            8.0,
                            &chars.iter().collect::<String>(),
                        );
                    }
                }
                cursor += 1;
                top -= height;
            }
            content.set_fill_rgb(0.08, 0.13, 0.20);
            pdf_text(&mut content, 35.0, 26.0, 9.0, "OmniSight | Reporting");
            pdf_text(
                &mut content,
                735.0,
                26.0,
                9.0,
                &format!("Page {}", pages.len()),
            );
            pdf.stream(stream_id, &content.finish());
            if cursor >= table.rows.len() {
                break;
            }
        }
    }
    pdf.pages(tree).count(pages.len() as i32).kids(pages);
    pdf.finish()
}
